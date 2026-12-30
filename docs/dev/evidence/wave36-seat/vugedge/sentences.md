# Every refusal as a sentence (SR1758)

Left: what the program printed, or its own name for it. Right: what a person reads now. The words in the examples (`s1`, `plate`, `5.5`) are whatever
stands in the document. To change a wording: one line in `unaos/libs/cad/doc_core/src/words.rs`, for section D in `vugface_core/src/words.rs`, for E in `brep_core/src`.

## A. A line that does not read

| was | is |
|---|---|
| `NoHeader` | the document does not begin with its header; make the first line vug-doc version=1 lin=1e-6 ang=1e-9 |
| `Version(2)` | this document is version 2, and this program reads version 1; open it with a newer program |
| `BadVerb` | a line begins with a statement's word in small letters, such as sketch, line or hole; check the first word here |
| `UnknownVerb("frob")` | there is no statement called frob; check its spelling |
| `BadId` | the name after the first word is missing, or holds something other than letters, digits, - and _, or stands where none goes; write one, or take it away |
| `DuplicateId("a")` | the name a is taken by an earlier line; give this one another |
| `UnknownRef("p0")` | there is no p0 on an earlier line; check the name, or move its line above this one |
| `CrossSketch("p1")` | p1 belongs to another sketch; name one of this sketch |
| `WrongTarget("s1")` | s1 is a sketch, and a body goes here; name one |
| `Unterminated` | a quote, a bracket or a parenthesis opened here is not closed on this line; close it |
| `BadEscape` | in quoted text a \ must be followed by \, ", n, r, t or u{..}; for a plain \ write it twice |
| `BadNumber` | this is not a number that goes here; write one like 12.5, and a count as a whole number from 0 up |
| `NonFinite` | nan and inf are not sizes; write a figure |
| `BadValue { key: "at" }` | at= takes two numbers in brackets, as [40 25]; a thread's and a point support's takes three |
| `BadValue { key: "zeta" }` | zeta= does not take this; check its words, and how many numbers it takes |
| `UnknownKey("zz")` | this statement takes no zz=; check its spelling, or take it away |
| `DuplicateKey("x")` | x= stands twice on this line; keep one |
| `MissingKey("y")` | y= is missing; add it |
| `SecondMachine` | a document has one machine; take one of the two lines away |
| `SecondStock` | a machine has one piece of stock; take one of the two lines away |
| `Orphan` | an axis, a tool, stock or a fixture belongs to a machine; put the machine's line above this one |
| `Trailing` | a key=value goes here, with a space before it; check what stands here, or take it away |
| `UnknownLib("shop")` | there is no machine library called shop; check the name, or put its file beside the document |
| `BadLib { name: "shop", at: Refusal { line: 3, col: 7, what: UnknownKey("dq") } }` | the machine library shop does not read: line 3, column 7: this statement takes no dq=; check its spelling, or take it away |
| `NotLibrary` | a machine library holds one machine, first and without loaded=, then its axes and tools; take the rest away |
| `SecondPhoto` | a document has one photo; take one of the two lines away |
| `IntoOnNew` | a new body goes into nothing; take into= away, or write as=join, as=cut or as=common |
| `SameBody("plate")` | body plate is named twice; name each body once |
| `Consumed { body: "pin", by: "b1" }` | the body pin was used up by b1 on an earlier line; name b1 instead |
| `DivisionByZero` | this divides by zero; change what stands after the / |
| `Domain("sqrt")` | sqrt takes 0 or more; change the figure inside it |
| `Domain("asin")` | asin takes -1 to 1; change the figure inside it |
| `Domain("acos")` | acos takes -1 to 1; change the figure inside it |
| `BadExpr` | the sum does not read from here; check its signs, its names and its parentheses |
| `UnknownFunction("foo")` | there is no function called foo; there are sqrt, abs, min, max, sin, cos, tan, asin, acos, atan2, pi and deg |
| `ArgCount { func: "min", want: 2, got: 1 }` | min takes 2 figures, and has 1 here |
| `NotPatternable("f0")` | a pattern repeats a cut, a join or a hole, and f0 is none of these; name one |
| `NotAnInteger { key: "count", value: 5.5 }` | count= is a whole number, and this comes to 5.5; change the sum |
| `TooManyInstances { count: 6000, max: 100 }` | a pattern makes 100 at most, and this asks for 6000; make it fewer, or split it in two |
| `SecondMaterial { body: "plate", first: "m1" }` | body plate already has its material from m1; a body has one material (edit m1 instead) |
| `NoMaterial { study: "t1", body: "plate", near: [] }` | study t1 is of body plate, which has no material, and no body it was made from has one; write `material <id> of=plate lib=<library id>` before the study |
| `NoMaterial { study: "t1", body: "u", near: [("plate", "steel")] }` | study t1 is of body u, which has no material (plate has steel; a joined, cut or mirrored body takes none of theirs); write `material <id> of=u lib=<library id>` before the study |
| `LoadKind { load: "l", found: ["force", "pressure"] }` | load l carries 2 of the load keys (force, pressure); a load carries exactly one of force, pressure, bearing, remote, moment, gravity |
| `Modes { study: "t1", asked: 40 }` | study t1 asks for 40 modes; a study takes 1 to 20 |
| `UnknownStd("M7")` | no size M7 in the table (ISO 273, M1.6 to M30); write the diameter as d=<mm> |
| `HoleKeys("a hole takes a counterbore or a countersink, not both")` | a hole takes a counterbore or a countersink, not both |
| `ThreadKeys("no such size in the table")` | no such size in the table |
| `ModesOnStatic { study: "t1" }` | study t1 has modes= but no kind=; modes are for kind=modal or kind=buckling |
| `KindOfSeveral { study: "t1", kind: "modal", contact: "c1" }` | contact c1 is in study t1, which is kind=modal: how much of a contact is pressed changes with the load, so there is no one stiffness for a frequency or a buckling; without the contact the two bodies are glued, and that is answered |
| `ContactBodies { contact: "c1", found: 3 }` | contact c1 is between two bodies, and of= names 3; write of=[<body> <body>] |
| `ContactFit { contact: "c1" }` | contact c1 has both interference= and clearance=; a fit is tight or loose, so keep one |
| `CycleOnKind { study: "t1", kind: "modal" }` | study t1 has cycle= and kind=modal; how long a part lasts is read from a stress study, so take one of the two out |
| `ContactOnCycle { study: "t1", contact: "c1" }` | study t1 swings its loads (cycle=) and contact c1 is in it: how much of a contact is pressed changes as the load swings, so the stress does not swing with it; glue the two bodies, take cycle= out, or put the loads on in steps (step=, or a bolt's preload=): then the last step's loads swing |
| `SwingOnStill { study: "t1", load: "l" }` | load l has swing=no and study t1 has no cycle=: none of its loads swing, so take swing=no out |
| `HeatKeys { heat: "w", found: ["held", "power"] }` | heat w carries 2 of held, power, film (held, power); it carries exactly one, and film= goes with air= |
| `HeatOnKind { study: "t1", kind: "modal" }` | study t1 has heat and kind=modal; heat enters a stress study only, so take one of the two out |
| `HeatAndTemperature { study: "t1", load: "l" }` | study t1 has heat and load l: both say how hot the part is; take one of the two out |
| `TimeAndReach { study: "t1" }` | study t1 has both time= and reach=; one asks how warm the part is after a time, the other how long it takes: keep one |
| `TimeOnOther { study: "t1", with: "cycle=" }` | study t1 has cycle= and time= or reach=: a part that is still warming is read as a stress or a temperature only; take one of the two out |
| `HeatRest { heat: "w" }` | heat w is on face=rest, every face no other heat names; only heat lost to air (film= air=) can be on all of those, so name one face for it |
| `SwingOnFixed { support: "f" }` | support f has swing=no and does not move, so it never swings; take swing=no out |
| `SwingOnStillSupport { study: "t1", support: "f" }` | support f has swing=no and study t1 has no cycle=: nothing of it swings, so take swing=no out |
| `SlidesWithFriction { contact: "c1" }` | contact c1 has both kind=slide, which is without friction, and mu=; keep mu= for faces that slide with friction, kind=slide for faces that slide freely |
| `StepOnFixed { support: "f" }` | support f has step= and does not move: it holds from the start, so take step= out |
| `SwingInSteps { study: "t1", item: "load l" }` | load l has swing=no and study t1 is in steps, whose last step swings while all before it stands; take swing=no out and give load l an earlier step |
| `StepOnKind { study: "t1", kind: "modal", item: "load l" }` | load l is put on in an order and study t1 is kind=modal, which reads one state only; take step= and preload= out |
| `HeatSteps { heat: "w", step: 1, other: 2 }` | heat w goes on in step 1 and another of this study's in step 2: what warms and cools the parts settles as one; give every heat the same step= |
| `AtWithoutConductance { contact: "c1" }` | contact c1 says at= and no conductance=; at= is the pressure in MPa its conductance is for |

`at= takes ..` stands for every key that takes one thing: the document says what, for each (`takes` in the same file). A key it has no words for gets the general
sentence, the `zeta=` row.

## B. A line that reads and cannot be made

`Brep: ..` in the left column is how the shape's own refusals were printed; their sentences are brep_core's and only lost that word. `Hole:`, `Thread:`, `Pattern:` and `Material:` stay: they say what kind of line it is.

| was | is |
|---|---|
| `BadRef("p1")` | p1 is not a line, and a line goes here; name one |
| `Conflicting` | this cannot hold together with the rules before it; take it away, or change its figure |
| `Diverged` | the sketch does not settle; take away the rule added last, or draw its points nearer to where they belong |
| `NoProfile` | the outline named does not close; join its ends |
| `NoProfile` | the outline named does not close; join its ends, or name an edge of one that does (l1, c2) |
| `Upstream("f1")` | it waits on f1, which could not be made; mend f1 first |
| `Brep: the rounding or chamfer runs into another edge there; keep it under 9.999 mm` | the rounding or chamfer runs into another edge there; keep it under 9.9995 mm |
| `Brep: that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order` | that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order |
| `InTheWay: something stands in the way of that rounding or chamfer: metal that stands proud across the rim (a fin, a key above its shaft), or` | something stands in the way of that rounding or chamfer: metal that stands proud across the rim (a fin, a key above its shaft), or a pocket across the foot; ease the edge before that is added, or keep it clear of the rim; it is there: [extrude cap_end 0 0] |
| `Make(DepthAboveTop)` | the cut's floor is not below its top; give a depth greater than 0 mm |
| `NoMachine` | there is no machine in the document; add a machine line above this one |
| `NoSuchEdge("extrude side 0 9")` | the edge [extrude side 0 9] is not on the body; pick the edge again |
| `AmbiguousEdge("extrude side 0 1")` | the edge name [extrude side 0 1] fits 2 edges of the body; pick the one you mean again |
| `EmptyBody` | nothing is left of the body; make the cut smaller, or move it |
| `MultipleSolids(2)` | the body would be in 2 pieces, and a body is one piece; change it so that it holds together |
| `EditPast: on=plate is the body as it was before hole, so this edit would be left out; write on=hole` | on=plate is the body as it was before hole, so this edit would be left out; write on=hole |
| `NoEffect: it takes nothing off plate: the shape taken away does not reach into plate` | it takes nothing off plate: the shape taken away does not reach into plate |
| `NotSweep` | only an extrude, a revolve or a sweep joins, cuts or keeps; name one |
| `SourceGone("swept extrude l2")` | the word [swept extrude l2] (entity l2) is on no face of the body (a later edit removed it, or its entity is gone); pick it again |
| `WrongKind("vertex [..]")` | [vertex [..]] names a corner, and an edge goes here; pick an edge |
| `NotManifold("edge [..]")` | the faces round a corner of [edge [..]] do not close, so it cannot be told apart; name another edge |
| `BadEdgeWord("rim 0": arity)` | the edge name [rim 0] does not read; pick the edge again |
| `Pattern: number 2 misses the body; have fewer of them, or bring them closer` | Pattern: number 2 misses the body; have fewer of them, or bring them closer |
| `Pattern: number 3 could not be made: there is no machine in the document; add a machine line above this one` | Pattern: number 3 could not be made: there is no machine in the document; add a machine line above this one |
| `Missed` | it misses the body; move it onto the body |
| `FullTurn(max 7)` | those steps come to a full turn or more; have 7 at most, or make the angle smaller |
| `Material(UnknownMaterial { id: "steel-x" })` | Material: there is no material called steel-x in the library; check the name |
| `NoSuchFace("extrude cap_end 0 0")` | the face [extrude cap_end 0 0] is no face of the body; its faces are [extrude cap_start 0 0] |
| `NoSuchFace("piece [..]")` | the piece [piece [..]] is not split off any more: its face is one face again, [extrude cap_start 0 0]; its faces are  |
| `AmbiguousFace("extrude cap_end 0 0")` | the face [extrude cap_end 0 0] is 2 faces of the body; name one by its source word:  |
| `AmbiguousFace("extrude cap_end 0 0")` | the face [extrude cap_end 0 0] is 2 faces of the body; choose one: [piece [..]] (12.0 mm^2, touches [swept extrude l1]) or a face no word tells apart (12.0 mm^2, touches [swept extrude l1]); the body's other faces are  |
| `BadFaceWord("cap": arity)` | the face name [cap] does not read; pick the face again |
| `Hole: the hole does not cut the face [extrude cap_end 0 0] it is on: it lies off it, or covers all of it; check at= and the diameter` | Hole: the hole does not cut the face [extrude cap_end 0 0] it is on: it lies off it, or covers all of it; check at= and the diameter |
| `FaceOnSeveral("extrude cap_end 0 0")` | the face [extrude cap_end 0 0] is a face of more than one of the study's bodies (a, b); add body=<id> to say which |
| `FaceOnNone("extrude cap_end 0 0")` | the face [extrude cap_end 0 0] is a face of none of the study's bodies (a); pick the face again |
| `NotInStudy("pin")` | body pin is not one of study t1's bodies; add it to the study's of=[...] |
| `Thread: M10 has no pitch of 1.1 mm; it has 1.5, 1.25, 1 and 0.75` | Thread: M10 has no pitch of 1.1 mm; it has 1.5, 1.25, 1 and 0.75 |

### A machining step that gives no program

| was | is |
|---|---|
| `OutsideEnvelope { at: 11, x: 210.0, y: 40.0, z: -5.00001 }` | the tool leaves the machine's reach at move 12, at 210 40 -5 mm; move the part, or use a larger machine |
| `FeedAboveMax { at: 0, feed: 9000.0, max: 5000.0 }` | move 1 asks for 9000 mm/min, and the machine does 5000 at most; lower the feed |
| `BadFeed { at: 2, feed: 0.0 }` | move 3 has no feed; give a feed greater than 0 mm/min |
| `RapidIntoStock { at: 4 }` | the fast move 5 runs through the stock; raise the safe height, or start the cut higher |
| `FixtureCollision { at: 5, fixture: "vise" }` | move 6 runs into the fixture vise; move the fixture, or the part |
| `UnknownTool { at: 0, tool: 3 }` | there is no tool 3 on the machine; add it, or name one that is there |
| `UnitsMismatch { program: Mm, machine: Mm }` | the program and the machine are not in the same units; set both to mm, or both to inch |
| `MachineInvalid { what: "safe_z outside envelope" }` | the safe height is outside the machine's reach; lower it |
| `OpOwed { op: "LaserCut", owed: "VUG-MAKE-LASER" }` | that step is not built yet; use drill, contour, pocket, face, rest or slice |
| `ContourDegenerate { what: "zero area" }` | the contour holds no area; draw it round something |
| `ContourSelfIntersects` | the contour crosses itself; draw it so that it does not |
| `ToolTooLarge { tool: 2 }` | tool 2 is too wide for this cut; use a narrower one |
| `DepthAboveTop` | the cut's floor is not below its top; give a depth greater than 0 mm |
| `Unsayable { dialect: Marlin, at: 6, what: "arc" }` | the machine's controller has no way to say move 7; choose another controller, or change that step |
| `Unsupported { line: 4, word: "G5" }` | line 4 of the machine's program holds a word that is not taken; take it out |
| `Parse { line: 4, what: "R arc with equal ends" }` | line 4 of the machine's program does not read; check it |
| `IslandOutsideOutline { island: 0 }` | island 1 is not wholly inside the outline; move it in |
| `OutlineSelfIntersects` | the pocket's outlines cross themselves or each other; draw them so that they do not |
| `NoRings` | no closed path could be laid in the pocket; make it wider, or use a narrower tool |
| `NoEntry { tool: 1 }` | tool 1 has no way into the cut: there is no room to wind down, and it does not cut at its centre; use a narrower tool, or one with cc=yes |
| `BadParameter { what: "chord not positive" }` | chord= takes more than 0 mm; change it |
| `OpenLoop { layer: 0, gap: 0.25 }` | the body is open at layer 1: its outline has a gap of 0.25 mm; mend the body there |
| `SliceInvalid { what: "part thinner than the first layer" }` | the part is thinner than the first layer; make that layer thinner |
| `StepoverLeavesCore { tool: 1 }` | tool 1 leaves uncut metal between its passes; make stepover= smaller than the tool is wide |
| `RestNoEntry { region: 0, tool: 2 }` | tool 2 has no way into what is left at place 1; use a narrower tool, or one with cc=yes |
| `BadParameter { what: "stock size not positive" }` | the stock has a side of 0 mm or less; give each a size |
| `BadParameter { what: "stepover outside (0, DC]" }` | stepover= takes more than 0 mm and at most the tool's width; change it |
| `BadParameter { what: "stepover not positive" }` | stepover= takes more than 0 mm; change it |
| `BadParameter { what: "tool radius not positive" }` | the tool is 0 mm wide; give it a width with dc= |
| `BadParameter { what: "rest tool not smaller than the first" }` | the second tool is not narrower than the first; use a narrower one |
| `BadParameter { what: "ramp angle outside (0, 90) degrees" }` | ramp= takes an angle between 0 and 90 degrees; change it |
| `BadParameter { what: "face rectangle min above max" }` | the two corners of the face are the wrong way round; swap lo= and hi= |
| `BadParameter { what: "cell not positive" }` | the step the cut is worked out in is too small; make it larger |
| `BadParameter { what: "non-finite vertex" }` | a corner of the body is no figure; mend the body |
| `BadParameter { what: "machine is not an FDM printer" }` | a slice is printed, and this machine is no printer; use a printer |
| `BadParameter { what: "empty triangle soup" }` | there is nothing to slice; give a body |
| `BadParameter { what: "tool number repeated" }` | two tools have one number; give each its own |
| `BadParameter { what: "envelope outside axis travel" }` | the machine's reach is larger than its axes travel; make it smaller |
| `BadParameter { what: "envelope min above max" }` | the two corners of the machine's reach are the wrong way round; swap them |
| `BadParameter { what: "axis min above max" }` | an axis ends before it begins; swap min= and max= |
| `BadParameter { what: "axis limit not positive" }` | an axis has a speed limit of 0 or less; give it one |
| `BadParameter { what: "fewer than 3 points" }` | the contour needs 3 points or more; add some |
| `BadParameter { what: "edge reverses" }` | the contour turns back on itself; take that point out |
| `BadParameter { what: "something new" }` | a figure of this step or of the machine is out of its range; check them |

### A material

| was | is |
|---|---|
| `MaterialField { id: "al-x", field: YoungXy }` | Material: al-x has no stiffness along its layers from a named source; choose another material, or add the figure with its source |
| `FieldNotInModel { id: "al-x", field: UltimateZ }` | Material: al-x has no such figure as breaking strength across its layers; choose another material |
| `NonPhysical { id: "al-x", field: Density, value: -1.0 }` | Material: al-x's density is given as -1, and it is greater than 0 in any material; correct it |
| `PoissonBounds { id: "al-x", field: Poisson, value: 0.7 }` | Material: al-x's Poisson's ratio is given as 0.7, and it lies between -1 and 0.5; correct it |
| `UltimateBelowYield { id: "al-x", yield_mpa: 200.0, ultimate_mpa: 100.0 }` | Material: al-x breaks at 100 MPa, below the 200 MPa it yields at; correct one of the two |
| `NotPositiveDefinite { id: "al-x", min_eigen: -1.0 }` | Material: al-x's stiffness figures do not go together; correct them |
| `NotReciprocal { id: "al-x", i: 0, j: 1 }` | Material: al-x's stiffness figures differ one way and the other; correct them |
| `UnitKind { id: "al-x", field: Density, unit: MPa }` | Material: al-x's density is given in MPa, which is no unit for it; correct the unit |
| `EmptySource { what: "by" }` | Material: a figure has no source named; name it |
| `NonFinite { value: NaN }` | Material: a figure of the material is no number; correct it |
| `InfillBelowSolid { density: 0.4 }` | Material: a printed part filled to 0.4 is not studied; print it solid, or study it as solid |
| `InfillOutOfRange { density: 1.4 }` | Material: a filling of 1.4 is outside 0 to 1; correct it |
| `Duplicate { id: "al-x" }` | Material: two materials are called al-x; rename one |
| `UnknownMaterial { id: "al-x" }` | Material: there is no material called al-x in the library; check the name |

## C. A proposed line that is not taken

Seen on the drawing: `frames/refused-offer.png`. The mark beside the line and the row at the foot of the sheet, before and after:

| | beside the line | at the foot |
|---|---|---|
| was | DISTANCE V2 SKETCH=S A=E1 B=E2 D=33 REFUSED RESIDUAL MAX=.. LIMIT=.. TERM=OUTLINE | nothing |
| is | DISTANCE V2 SKETCH=S A=E1 B=E2 D=33 REFUSED | V2 REFUSED: IT LIES 1.4 MM OFF THE MEASURED OUTLINE, AND 0.9 MM IS ALLOWED; CHANGE ITS FIGURE, OR MEASURE AGAIN |

With more than one refused, the foot speaks of the one in focus: Tab, or the pointer on its mark, reads the next.

| was | is |
|---|---|
| `NotOneLine` | a proposal is one line; this is none, or several |
| `Lex(Refusal { line: 3, col: 7, what: UnknownRef("p0") })` | line 3, column 7: there is no p0 on an earlier line; check the name, or move its line above this one |
| `Replay([Failure { line: 9, id: "c1", fault: Conflicting }, Failure { line: 12, id: "p1", fault: Upstream("e2") }])` | c1: this cannot hold together with the rules before it; take it away, or change its figure; p1: it waits on e2, which could not be made; mend e2 first |
| `Redundant` | the sketch holds this already; leave it out |
| `BadMeasurement` | there is no measurement to judge it by; measure again |
| `NoGeometry` | there is no closed outline or body to measure yet; draw one first |
| `Tess(Unsupported("trimmed curved face"))` | the body could not be measured: that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order |
| `Residual { max_mm: 0.4, limit_mm: 0.1, term: Outline }` | it lies 0.4 mm off the measured outline, and 0.1 mm is allowed; change its figure, or measure again |
| `Worse { rms_mm: 0.3, before_mm: 0.1, sigma_mm: 0.05 }` | it fits worse: 0.3 mm off, 0.1 mm before it, and 0.05 mm more is allowed; change its figure |
| `UnmatchedLoop { replayed: 2, measured: 1 }` | the sketch has 2 outlines and 1 was measured; draw or measure the ones that are missing |
| `UnmatchedShape { index: 0, kind: "sphere" }` | the measured sphere, number 1, has no face of its kind on the body; draw it first |
| `UnmatchedShape { index: 0, kind: "thickness" }` | there is no body to hold the measured thickness against; draw it first |

## D. What the screen refuses itself

The sketch, a figure typed in it, an edge that is kept by its number, a mesh file that does not read, and a body that no STEP file holds, in that order. A mesh file's sentence
follows its name. Seen in the sketch: `frames/refused-in-the-sketch.png`: both figures that contradict are red, and why stands at the top left.

| was | is |
|---|---|
| `Conflicting([ConstraintId(3)])` | that cannot hold together with the rules before it; take one away, or change a figure |
| `Redundant([ConstraintId(3)])` | the sketch holds that already; leave it out |
| `Diverged` | the sketch does not settle; take away the rule added last |
| `Invalid` | a length is greater than 0; type one, as 12.5 |
| `Invalid` | that is no figure; type one, as 12.5 |
| `Invalid` | there is nothing there to measure; pick the lines or the points again |
| `Ambiguous { kind: Edge, count: 2 }` | kept by its number, as its name fits more than one edge; a change to the sketch may move it to another edge |
| `NotManifold { vertex: Id(3) }` | kept by its number, as the faces round one of its corners do not close; a change to the sketch may move it to another edge |
| `NoSuch { kind: Edge }` | kept by its number, as it has no name in the document; a change to the sketch may move it to another edge |
| `WrongKind { want: Edge, got: Face }` | kept by its number, as it has no name in the document; a change to the sketch may move it to another edge |
| `TooShort { len: 3 }` | the file is cut short, or is no STL file; export it again |
| `CountMismatch { count: 9, len: 84 }` | the file is cut short, or is no STL file; export it again |
| `Ascii { line: 4, expected: "facet" }` | line 4 does not read as STL, where facet goes; export the file again |
| `Number { line: 4 }` | line 4 holds something that is no number; export the file again |
| `NotStl` | the file begins as an STL file and is not one; export it again |
| `NotPly` | the file is no PLY file; export it again |
| `Header { line: 2 }` | line 2 of the file's header does not read; export it again |
| `Format("binary middle")` | the file is written in the form binary middle, which is not read; export it as ascii or binary |
| `Type("half")` | the file holds figures of the kind half, which are not read; export it with plain numbers |
| `NoVertexXyz` | the file has no points with x, y and z; export the mesh with its points |
| `NoFaceList` | the file has points and no faces; export the mesh with its faces |
| `Truncated { element: "face", index: 3 }` | the file is cut short; export it again |
| `Number { line: 9 }` | line 9 holds something that is no number; export the file again |
| `IndexOutOfRange { face: 0, index: -1 }` | face 1 names a point that is not in the file; export it again |
| `ShortFace { face: 0 }` | face 1 has fewer than three corners; mend the mesh and export it again |
| `Number { line: 3 }` | line 3 lacks a number, or holds something that is none; export the file again |
| `ZeroIndex { line: 3 }` | line 3 names a point that is not in the file; export it again |
| `IndexOutOfRange { line: 3, index: 8 }` | line 3 names a point that is not in the file; export it again |
| `ShortFace { line: 3, corners: 2 }` | the face on line 3 has fewer than three corners; mend the mesh and export it again |
| `Utf8` | the file is no text, so no OBJ file; export it again |
| `Unwritable { what: "solid with a void shell" }` | the body has a hollow with no way in, which this STEP writer cannot say; open the hollow, or save an STL file |
| `Unwritable { what: "edge out of range" }` | the body holds something this STEP writer cannot say; save an STL file, or change the shape a little |
| `NoShape` | the STEP file could not be made; save an STL file, or change the shape a little |
| `Units { instance: 3, what: "length" }` | the STEP file could not be made; save an STL file, or change the shape a little |
| `line 5: Invalid`, two figures typed in a row that takes one | line 5: this row takes one figure, and two are typed; keep one |
| `tessellate: ..` | the body cannot be drawn: and the shape's sentence |
| `export: the body is not a closed valid solid: ..` | export: the body cannot be written: and the shape's sentence |
| `export: the design has no body` | export: the design has no body; draw one first |
| `refused by the sketch Conflicting([..])`, on a photo | refused by the sketch: and its sentence |
| `refused by the sketch outer a names no face slot`, on a photo | refused by the sketch: there is no outline a in it; pick the outline again |

## Two pictures taken again

| was | is |
|---|---|
| ![was](frames/was/pitch-refused.png) | ![is](../cadjoin/frames/pitch-refused.png) |
| M10 HAS NO PITCH OF 1.1 MM / IT HAS 1.5 MM (COARSE) AND 1.25, 1, 0.75 MM (FINE / RECALLED FROM ISO 261, .. | the same words in two rows, not cut at "FINE" |
| ![was](frames/was/edge-tool-too-large.png) | ![is](../vugtorus/frames/edge-tool-too-large.png) |
| RADIUSTOOLARGE: THE ROUNDING OR CHAMFER RUNS INTO ANOTHER EDGE THERE / KEEP IT UNDER 10 MM | THE ROUNDING OR CHAMFER RUNS INTO ANOTHER EDGE THERE / KEEP IT UNDER 10 MM |

## E. Two of the shape's own

| was | is |
|---|---|
| fillet or chamfer along a cut cylinder face: fillet or chamfer the edge before cutting the keyway or slot, of a saddle, a hole's mouth or a sloped flat's edge, where there is no keyway and no slot | a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither; leave it square |
| `Undecidable`: the shape could not be made there; change its size or its place a little | the cut leaves a strip of a round face thinner than the program can tell from its edge; move the cut a little, one way or the other |

The first still says the old words of a straight edge or a round one: those are the edges a keyway or a slot leaves on a shaft.

## F. Since: two rounds of one width (SR1816), a point in the middle (SR1815), a slanted hole (SR1813)

| was | is |
|---|---|
| the hole meets another round face in a way that is not built: as wide as the shaft or the hole it crosses, breaking out through its side, or meeting a cone or a rounded edge; change its width or move it | the hole meets another round face in a way that is not built: breaking out through its side, or meeting a cone or a rounded edge; change its width or move it |
| the same, for a hole as wide as its shaft | what is left would hang together at points only, as where a hole is as wide as the shaft or the hole it crosses; make it narrower |
| a cross hole that leaves a wall thinner than a thousandth of the shaft's radius: make it narrower or move it toward the axis, for two rounds a millionth of a millimetre apart in width | two rounds that cross there are of nearly one width, or their axes nearly meet, and not quite: make them the same width and let their axes meet, or make one clearly narrower |
| a flat face and a rounded edge or a bend only touch there, or as good as; move one into the other a little, or clear of it: where the face comes to a point | a rounded or tapered face comes to a point in its middle, and the other body's face runs through that point; move the cut so that it takes the point right away, or blunt the point by a small flat first |
| a round hole or bar runs at a slant across a rounded edge or a bend: only one square to the ring, or along its axis, leaves an edge with an exact curve, so this one is not built; make it square, or keep it clear of the rounding | it builds; within 3 degrees of running along the rounding: a round hole or bar runs nearly along the rounded edge or the bend it crosses, within 3 degrees of it: give it a steeper slant, make it square, or keep it clear of the rounding |
| a mesh with four triangles on one edge, nothing said | the metal left beside a cut is thinner than the mesh can be made, so its two sides run together: ask for a finer mesh, or move the cut to leave more metal, or none |

## G. A scan, a picture, a map, a tolerance (SR1812)

Every sentence, with the name it had in the code: `unaos/libs/cad/scan_core/tests/words.txt`, `unaos/libs/cad/photo_core/tests/words.txt`, `tools/scan/tests/words.txt`. A few, as they stood and as they stand:

| was | is |
|---|---|
| scan: refused ManyFramesNoPose { frames: 3 } | scan: the file has 3 pictures and nothing says where each was taken from; give --track, --poses or --turntable, or pick one with --frame |
| scan: refused NoIntrinsics { index: 0 } | scan: picture 1 has no lens figures; give them as --fx --fy --ppx --ppy |
| scan: refused Recording(Truncated { index: 2, offset: .., need: .., have: .. }) | scan: the recording is cut short in its part 3; record it again |
| plane: refused NoConsensus | plane: refused: no plain shape fits enough of the points; scan more of it, or closer |
| loop: candidate new=8 old=0 refused Lost { inliers: 3, residual_mm: 6.25 } | loop: candidate new=8 old=0 refused: the two pictures lie 6.25 mm apart when laid together; pass the start again, slower |
| boundary_loops=refused:NonManifold { edge: [1, 2], uses: 3 } | boundary_loops=refused: 3 triangles meet on one edge of the surface, where two is the most; scan with a coarser grid |
| refused NoAlignment rms=19.144 pairs=812, in the map's corner | refused: the scan does not lie on the design: 19.144 mm off where the two were matched; check that it is this part, or start with the two nearer each other |
| refused Unconstrained level=2 | refused: the scan could slide along the design, as it shows too few of its sides; scan more sides of the part |
| GdtFace nosuch | the design has no face called nosuch; give a name as the report lists it |
| GdtKind lid cylindricity | lid is not a round shaft or hole, so it has no cylindricity; name one that is |
| GdtDatum lid DatumFit { label: 'B', face: 1, n: 3 } | lid: datum B has 3 scanned points well inside it, too few to stand on; scan that face, or name a larger one |
| usage: gdt .., for a kind or a figure that does not read | the same, and after it: there is no tolerance called roundness; there are flatness, cylindricity, position and profile |
| ReportNoPath | the design has not been saved, so there is no place beside it for the report; save it first |
| DesignEmpty | the design has no body to measure against; draw one first |
| photo NoGrid { a: 0, b: 2 } | the paper's lines were not found; lay the part on squared paper, with its lines showing on every side, in even light |
| refused side NoCamera tilt=1 | refused side: how high the camera was cannot be told from this picture; give its height in mm, or take the picture leaning 6 degrees or more |
| refused side NoFirstPhoto | refused side: no photo is open to set a side photo against; open the one from above first |
| image Truncated | the picture file is cut short; copy it again |

Two as the screen shows them: `../vugcross/frames/scan-apart.png`, `../vugcross/frames/side-no-lines.png`.

## H. From the fourth ten parts (SR1872)

| was | is |
|---|---|
| the edge name [..] fits 2 edges of the body; pick the one you mean again | the edge name [..] fits 2 edges of the body: [whole name] and [whole name]; write the whole name of the one you mean. More than four: the first four "and 2 more" |
| the same, where no name tells them apart, as the two halves of one round edge | the edge name [..] fits 2 edges of the body, and no name tells them apart; name another edge, or change the model so that they differ |
| the face [..] is 2 faces of the body; choose one: [whole name] (316.6 mm^2, touches ..) or [whole name] (..); the body's other faces are .., .., .. | the face [..] is 2 faces of the body: [whole name] (316.6 mm^2, touches ..) and [whole name] (..); write the whole name of the one you mean |
| fillet or chamfer along a cut cylinder face: fillet or chamfer the edge before cutting the keyway or slot | the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; leave it square, or, where the edge is already there before that cut, ease it first |

A name that fits no face still lists the body's faces, as before.

## I. A ball that is cut (SR1930)

| was | is |
|---|---|
| that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order: a neck, a cross hole or a flat on a ball | it builds, clear of the two points on the line the ball was turned about |
| the same, for a dome or a knob's end | a cut across a ball face that holds the point it was turned about (the top of a dome, the end of a knob): that is not built yet; draw the ball turned about another line, so that a flat or a neck stands at both ends of that line, or take the point away first by a small flat |
| a round face and a ball face cut into each other there along an edge that is not built; keep them apart, or change the size or the place of one | a round hole or bar passes beside the middle of a ball face, and its edge there is no circle, which is not built yet; let its line run through the ball's middle, or keep it clear of the ball |
| nothing said | a round or tapered face there runs nearly through the middle of a ball and not quite, so that its edge is not quite a circle: let its line run through the ball's middle |
| that cut leaves a round face in a shape that is not built: an edge that is neither straight nor round against a ball | the edge of a cut runs into, or within the tolerance of, a ball face of the other body, where no exact point is known: that cut is not built yet: move it clear of the ball, or make that cut first |
| a study of such a part: no part, so no sentence | study t1 (line 18) did not mesh: the face [..] is a ball face with a cut in it (a neck on a ball, a cross hole through it, a flat on its side): this part can be modelled and exported but not yet studied |

## J. A rim that a seam parts (SR1931)

| was | is |
|---|---|
| the edge name [..] fits 2 edges of the body, and no name tells them apart; name another edge, or change the model so that they differ: of a neck's rim on a ball or a ring | the name is the whole rim's, and what is said is about the rounding: the edge runs along a round face that has been cut or joined to, ..; or, on a ring: a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither; leave it square |
| on the screen: kept by its number, as its name fits more than one edge; a change to the sketch may move it to another edge | nothing: it has a name |

Where a piece of the rim is missing the old sentence stands.

## K. A rounding on a ball (SR1932)

| was | is |
|---|---|
| the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; ..: the root of a neck on a ball, a hole's mouth in one | a rounding builds; a chamfer says it still |
| two tapered or rounded faces lie on each other; make one a little larger, or draw both as one outline: two parts of one ball, each clear of the ball's poles | it builds; a part that holds a pole says it still |
| nothing said | two ball faces there are of nearly one size and place, and not quite: give them the same middle and radius, or make one clearly larger |

## L. A ball that keeps its poles (SR1933)

| was said | is said now |
|---|---|
| a cut across a ball face that holds the point it was turned about (the top of a dome, the end of a knob): that is not built yet; .. (section I) | it builds |
| a round hole or bar passes beside the middle of a ball face, and its edge there is no circle, ..: a scallop down the side of a knob, a hole down a dome beside its middle | it builds, where its line runs along the line the ball was turned about |
| the same, at any other angle | a round hole or bar passes beside the middle of a ball face at a slant to the line the ball was turned about, and that edge is not built yet; let its line run through the ball's middle, or along the line the ball was turned about, or keep it clear of the ball |
| nothing said | the edge of a cut runs through the point a ball face was turned about (the top of a dome, the end of a knob), or within the tolerance of it: move the cut a little to one side, or let a flat hold the whole line the ball was turned about |
| nothing said | a round cut down the side of a ball just reaches the ball's widest place there, where its edge crosses itself: make the cut narrower or wider, or move it in or out, by a thousandth of the ball's radius at least |
| a face from another program that holds a pole and has no edge to it (a STEP file so written is refused where it is read, by the face) | a cut across a ball face that holds the point it was turned about, and no edge of the face runs to that point: that is not built; draw the ball as an outline turned right round |

## M. Two rounds that cross, neither through the other (SR1935)

| was said | is said now |
|---|---|
| a round face and a round face cut into each other there along an edge that is not built; ..: a disc cutter set into a shaft, a relief hole that reaches a bend | it builds, where one of the two faces ends before the side of the other |
| the same, where neither does | a round cut set across a round face reaches the side of it there, or nearly, where its edge turns too sharply to be followed: end the cut 0.301 mm sooner on that side, or on both if it stands evenly |
| the same, for a hole that runs right past both sides | a round face and a round face cut into each other there along an edge that is not built; .., as before |
| a round hole across a taper must pass wholly inside it: this one breaks out through the side or the point; ..: a disc set into a taper (SR1936) | it builds, where one of the two faces ends before the side of the other; else the figure, as above; past both sides, as before |
| a study of such a part: no part, so no sentence | study t1 (line 31) did not mesh: UnsupportedCurve: the edge [..] is where a round cut is set part way into a round face; the mesher takes lines, circles and the edge a cut leaves on a cylinder or a cone; a round cut is set part way into a round face there (the seat of a half-round key): this part can be modelled and exported but not yet studied |

## N. A straight edge along a round face (SR1938)

| was said | is said now |
|---|---|
| the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; ..: a web's root on an eye, the lip of a slot or a square keyway | it builds, where both ends of the edge stand on flats square to it; else as before |
| the same, for a size that does not fit | the rounding or chamfer runs into another edge there; keep it under 6.23 mm |
| nothing said | no rounding fits in that corner between the flat and the round face; leave it square |

## O. Since: checking, turning and printing a part (SR1955 to SR1961)

| the program's own | is |
|---|---|
| `Follow: h is not a hole; drill a hole or a pattern of one` | h is not a hole; drill a hole or a pattern of one |
| `SecondSetup` | a machine has one setup; put both figures on one line |
| `LayerNotFilled { z: 12.4 }` | the walls of the layer at 12.4 mm cannot be laid out, so nothing is sliced; the body may cross itself there: mend it, or change its shape a little |
| `BelowFloor { at: 3, past: 1.8026, under: 0.0 }` | move 4 goes 1.81 mm below the stock, and nothing is said to be free there; say what lies under the stock with setup under=<mm> (a spoil board, the gap between parallels), or use thicker stock |
| `BelowFloor { at: 3, past: 1.8026, under: 1.0 }` | move 4 goes 1.81 mm below the stock, and under= says 1 mm is free there; raise the cut, use thicker stock, or put more room under it and say so with under= |
| `BesideStock { at: 3, past: 0.5 }` | move 4 goes 0.5 mm below the stock's underside beside the stock, and only what is right under it is said to be free; keep the tool over the stock there, or raise the cut |
| `TooDeepForTool { at: 3, tool: 2, deep: 41.0, lf: 40.0 }` | move 4 cuts 41 mm deep, and tool 2 is 40 mm long; use a longer tool, or cut less deep |
| `PlungeInMetal { at: 3, tool: 1 }` | move 4 feeds tool 1 straight down into solid stock, and it is not said to cut at its centre; use one that does (cc=yes), drill there first, or start the cut outside the stock |
| `RapidCuts { at: 3, tool: 1 }` | the fast move 4 runs tool 1 through material that is still there; cut it away first, or raise the safe height |
| `Gouge { at: 3, deep: 0.2, x: 1.0, y: 2.0, z: 3.0 }` | move 4 cuts 0.2 mm or more into the finished part, near 1 2 3; make the cut smaller, move it, or use a narrower tool |
| `PartOutsideStock { by: 0.5 }` | the part stands 0.5 mm outside its stock; use larger stock, or move it with origin= |
| `CheckTooLarge { needs: 9, max: 8 }` | this program is too long or its stock too large to check here with a tool this small, so it is not checked; split it into documents, or check it on a larger machine |
| `Stopped` | the check was stopped; nothing is known of this program yet |
| `NotCheckable { what: "no stock" }` | there is no stock in the document, so the program cannot be checked against it; add a stock line |
| `NotCheckable { what: "no program" }` | there is no program to check; add an operation, or mend the ones that failed |
| `NotCheckable { what: "several parts" }` | the operations cut more than one body, and one is checked at a time; keep one body a document |
| `NotCheckable { what: "part not closed" }` | the finished part cannot be laid out to check against; change its shape a little |
| `NotCheckable { what: "a move that cuts nothing" }` | the program holds a step that cannot be checked by cutting, so it is not checked |
| `NotThisMachine { at: 0, lathe: true }` | the machine is a lathe, and this program is not a lathe's; use turn on=<revolve>, or another machine |
| `NotThisMachine { at: 0, lathe: false }` | this is a lathe's program, and the machine is not a lathe; write kind=lathe2 on the machine's line |
| `ChuckNotSaid` | nothing says how much of the bar the chuck holds, so no tool may come near it; say so with setup chuck=<mm> |
| `InChuck { at: 3, past: 0.5 }` | move 4 brings the tool 0.5 mm into the length the chuck holds; use a longer bar, hold less of it, or turn less far with to= |
| `PastCentre { at: 3, past: 0.5 }` | move 4 goes 0.5 mm past the centre line, where the metal comes up behind the tool; stop at the centre |
| `WallTooSteep { z: -20.0, wall: 90.0, edge: 32.0, back: true }` | the outline goes down toward the chuck at 90 degrees, 20 mm from the free end, and the back of this tool clears 32; turn the part round for it (flip=, a second setup in a document of its own) and stop here before it with to=, or use a more pointed tool |
| `WallTooSteep { z: -20.0, wall: 90.0, edge: 72.5, back: false }` | the wall 20 mm from the free end stands at 90 degrees, and this tool's leading edge clears 72.5; use a tool with a larger lead= |
| `GrooveTooNarrow { z: -20.0, nose: 0.4 }` | the groove 20 mm from the free end is narrower than the tool's nose, 0.4 mm in radius; use a tool with a smaller nose, or stop before it with to= |
| `BarTooThin { by: 0.5 }` | the bar is 0.5 mm too thin, on the radius, for the part; use a thicker bar |
| `BarTooShort { by: 0.5 }` | the bar ends 0.5 mm short of the part's free end; move it out with origin=, or use a longer one |
| `CutTooDeep { at: 3, tool: 1, deep: 3.0, max: 2.0 }` | move 4 takes a cut 3 mm deep, and tool 1 takes 2 mm; cut in more steps, or start where the metal is already away |
| `Hangs { z: 12.4, area: 35.0, of: 210.0 }` | at 12.4 mm above the bed 35 mm2 of a layer's 210 start in the air, and supports are not made here; turn the body with up=, change it, or say what may hang with air=<mm2> and overhang=<degrees> |
| `PlasticOff { z: 12.4, laid: 3.0, holds: 9.0 }` | the layer 12.4 mm above the bed is laid 3 mm3 of plastic, and the body holds 9 there: walls thinner than their beads are not laid right; use fewer perimeters= or a smaller width=, or make the wall thicker |
| `PlasticOutside { at: 3, z: 12.4 }` | move 4 lays plastic outside the body, 12.4 mm above the bed; slice the body again |
| `NotCheckable { what: "no printing figures" }` | nothing in the document says how the part is to be printed; use slice on=<body> |
| `BadParameter { what: "no round bar" }` | a lathe turns a round bar; write stock shape=cylinder with its radius, its length and where its end in the chuck is |
| `BadParameter { what: "not a turning tool" }` | that tool is no turning tool; name one with kind=turning, its lead= and back= angles above 0 and together under 180 |
| `BadParameter { what: "the stretch to turn" }` | from= and to= are distances from the free end, from= the smaller, to= within the part; change them |
| `BadParameter { what: "where the stretch starts" }` | a stretch that starts past the free end starts where the part is widest; move from= |
| `BadParameter { what: "feed or speed not positive" }` | feed=, finish= and rpm= take more than 0; change them |
| `BadParameter { what: "overhang outside [0, 90)" }` | overhang= takes 0 to less than 90 degrees from upright; change it |
| `BadParameter { what: "air negative" }` | air= takes 0 mm2 or more; change it |

## P. A drill's point (SR1987)

| was said | is said now |
|---|---|
| that cut leaves a round face in a shape that is not built; ..: a narrower drill through a drilled hole's pointed bottom, before or after it | it builds |
| a round hole across a taper must pass wholly inside it: this one breaks out through the side or the point; make it narrower, or move it toward the axis | the same, and after it: ; where the taper is a drill's point, drill that hole deeper, so that its full width is crossed, or drill along its line |
| a cut across a cone that comes to its point: that is not built yet; blunt the point by a small flat, or make the cut before the point | a cut across a cone that comes to its point: that is not built yet; a hole or a flat square to the cone's own line builds; else blunt the point by a small flat, or make the cut before the point |

## Q. A tapped hole (SR1990)

| was said | is said now |
|---|---|
| M8 x 1.25 is tapped in a hole 6.647 to 6.75 mm wide, and this one is 9 mm; bore it 6.75 mm | M8 x 1.25 is tapped in a hole 6.647 to 6.8 mm wide (8 - 1.25 is 6.75, and the drill charts give 6.8), and this one is 9 mm; bore it 6.8 mm |
| the same for M10 x 1.25 to 8.75 mm, M12 x 1.25 to 10.75 mm | to 8.8 mm, to 10.8 mm, each with its reason. Every other size as it was |

## R. Two outlines very near each other (SR1999)

| was said | is said now |
|---|---|
| the shape could not be made there; change its size or its place a little: a flat face with two outlines nearer than the mesh's chord | it is drawn finer, and builds, down to about a thousandth of a millimetre |
| the same, nearer than that | two edges of a face run so close to each other there that the face cannot be drawn between them; move one of them further off, or onto the other |

## S. A web's foot (SR1989, SR2105)

| was said | is said now |
|---|---|
| that edge cannot be rounded or chamfered yet; ..: a web's foot against a round boss; a curved vane's into its hub; a drafted block's top edges | it builds |
| the same: a web's foot that runs into a boss's foot rounded before it; and, the web's rounded first, the boss's: the rounding or chamfer runs into another edge there; keep it under 1.5 mm (nothing under it built) | that edge runs into a rounding made before it, and three roundings do not meet in one corner yet; leave one of the two square |
| the same: a round edge and a straight one that meet at a corner, in one list | a round edge and a straight one meet at a corner there, and the two are not rounded or chamfered together yet; ease the round one by itself, and leave the straight one square |

## T. Walls that lean (SR1988)

| was said | is said now |
|---|---|
| fillet chain: a wall not perpendicular to the face | it builds, where all the walls lean by one angle |
| the same, or the edges meet at a corner whose rounding is not built; ..: walls of different leans in one run | the walls along those edges do not all lean by one angle, and one rounding or chamfer along them is not built; give all of those walls one taper, or none |

## U. A long check (SR1991)

| was said | is said now |
|---|---|
| laying this part out takes more than two seconds, and that stretch cannot be stopped once begun: Esc closes this view at once, and the next check waits for it | laying this part out takes more than two seconds; Esc stops it |

## V. A part drawn before what holds it (SR1992)

| was said | is said now |
|---|---|
| line 9, small: the body would be in 2 pieces, and a body is one piece; change it so that it holds together | on opening a document, where moving that one line is all it takes: line 9, small: it does not touch rod yet, so the body would be in 2 pieces; line 19, web, reaches both: move line 9 to below line 19 |

## W. Machining steps (SR1962 to SR1969)

New refusals; each was no step at all before. `..` stands for a figure or a name.

| in doc_core src | is said |
|---|---|
| follow.rs | .. has a countersink, and an end mill cuts no sloped wall; drill its bore with drill on=.., and cut the countersink with countersink on=.. |
| rims.rs | tool .. has no cone at its end; name one with kind=chamfer, its dc=, tip= and angle= |
| rims.rs | .. is .. degrees and tool .. is ..; use a tool within .. degrees of it, or change the drawing |
| rims.rs | .. is not a hole; .. a hole that has one, or a pattern of it |
| rims.rs | the countersink of .. is .. mm wide and tool .. is ..; use one as wide or wider |
| rims.rs | tool .. is .. mm wide at its flat point, and the hole of .. is .. mm: the point would cut a step into it; use a tool with a smaller tip= |
| rims.rs | .. is a slot, and its counterbore is one too; cut it with pocket on=.. |
| rims.rs | the counterbore of .. is .. mm wide with a flat floor, and tool .. is not a flat end of .. mm; name one that is, or cut it with a narrower one by pocket on=.. |
| rims.rs | a counterbore is fed straight down, and tool .. is not said to cut at its centre; write cc=yes on its line if it does, or cut the counterbore with pocket on=.. |
| rims.rs | .. has no ..; give the hole .., or take this step out |
| rims.rs | .. does not open upwards, so this machine cannot reach it from above; put this step after a side line (side <id> down=<the face it then stands on> zero=[x y z]) |
| rims.rs | the holes of this pattern open at different heights; .. each on its own |
| rims.rs | an edge .. eases does not lie level on this side, or another cut ends in it, and the tool runs level; chamfer that one by hand, or on a side where it lies level |
| rims.rs | a round edge .. eases goes only part of the way round, and this step runs whole circles and straight edges; cut that one by hand |
| rims.rs | .. is not a chamfer; bevel names the chamfer whose edges it runs along |
| sides.rs | this side's frame cannot be read |
| sides.rs | only a mill cuts a part again from another side here; a lathe or a printer is the first side, so put it before this line, or in a document of its own |
| sides.rs | nothing is cut on this side; add an operation after its line, or take the line out |
| sides.rs | .. is not flat, and a part is set down or set against a flat face; name another, or say which way is up with up= |
| sides.rs | nothing says which way is up on this side |
| sides.rs | up= is the way of the design that points up on this side, as [0 0 -1]; give it a length |
| sides.rs | x= is the way of the design that lies along the machine's X, and this one points up or down, or nowhere; give one that lies flat |
| sides.rs | the body cannot be laid out to see how it stands; change its shape a little |
| sides.rs | the part cannot stand on ..: some of it reaches .. mm lower; name the face it stands on, or say which way is up with up= |
| sides.rs | .. does not stand square to the machine's X or Y on this side, so nothing can be set against it; name another, or turn the part with x= |
| turning.rs | there is no round hole in the middle of this end of the body; name the other end with flip=yes, or drill and bore only where there is one |
| turning.rs | say how the cut ends: stub=<how thick a stub is left to break or saw>, or past=<how far past the centre the blade goes>, one of the two |
| turning.rs | turning needs a lathe, and this document's machine is none; write kind=lathe2 on the machine's line, in a document of its own if the part is milled too |
| turning.rs | .. is no thread that stands on the part; name a thread line that gave no fault |
| turning.rs | .. is in a hole, and only a thread on the outside is cut here; tap it, by hand or on its own machine |
| turning.rs | .. does not stand on the axis the part is turned about, so a lathe cannot cut it as the part is held |
| turning.rs | an ISO metric thread's sides stand at 60 degrees and tool ..'s point is ..; use one within .. degrees of 60 |
| turning.rs | the part is thicker than .. between the free end and the thread, so the tool cannot come to it from there; cut it from the other end with flip=yes, on a side of its own |
| turning.rs | no hole is drilled for the boring bar to go into; put a drill <id> on=.. to=<how far in its point goes> before it |
| words.rs | the document changed since the check; check it again |
| words.rs | move .. runs .. into the fixture ..; move the fixture, use a longer tool, or .. |
| words.rs | the hole is .. mm wide when tool .. goes in, and it needs .. mm; drill a wider one first, or use a slimmer boring bar |
| words.rs | move .. takes tool .. into the bar at .. mm across, and the tool itself is up to .. mm wide; use a slimmer boring bar |
| words.rs | the hole widens again .. mm from the free end, and a boring bar cuts none that is wider inside than at its mouth; stop before it with to=, or bore it from the other end, which is a second setup |
| words.rs | move .. comes after the part was cut off its bar, and nothing holds it then; cut the part off last |
| words.rs | tool .. is .. mm wide, and this thread's groove is .. mm at its full depth; use a wider one |
| words.rs | at .. turns a minute this pitch is faster than the machine moves along the bar; turn at .. or slower |
| words.rs | in= gives the tool .. mm ahead of the thread, and it needs .. mm to come up to speed clear of the bar; make in= larger, or turn slower |
| words.rs | out= gives the tool .. mm past the thread to come out of the metal in, and it needs a pitch, .. mm; make out= larger |
| words.rs | past the thread's end there are .. mm before the part gets thicker or ends, and the tool needs .. mm to come out in; draw a relief there, make the thread shorter, or use a smaller out= or a narrower tool |
| words.rs | move .. cuts a thread from another place, at another pitch or at another speed than the pass before it, so it would cut across it; start every pass alike |
| words.rs | this side cannot be checked, since the sides before it are not known; check the document from its first side |
| words.rs | a drill on a lathe cuts on the centre line only; move it there |
| words.rs | holder and nose shapes are checked on a mill only; take those lines out, and see to the holder by hand |
| words.rs | each section of a holder or a nose is [bottom width, top width, height], all above 0 mm, and a holder has one at least; change it |
| words.rs | shank= is [how far up the tool cuts, how wide it is above that], both above 0 mm, the first less than the tool's lf=; change it |
| words.rs | a tool with a cone at its end cuts no upright wall and no flat floor; use an end mill here |
| words.rs | that tool has no cone at its end; name one with kind=chamfer, its dc=, tip= and angle= |
| words.rs | the chamfer is as high as the tool's cone or higher; use a wider tool |
| words.rs | the hole is too narrow for this tool to go round inside it; use one with a smaller tip= |
| words.rs | a tool has two holder lines; keep one |
| words.rs | that tool is no boring bar; name one with kind=boring, its lead= angle from 90 to less than 180, its dmin= wider than its nose |
| words.rs | that tool is no parting blade; name one with kind=parting, its width= and its lf=, how deep it reaches |
| words.rs | stub= takes more than 0 mm and less than the bar is wide; change it, or use past= to cut right through |
| words.rs | past= takes 0 mm to half the blade's width; change it |
| words.rs | that tool cuts no thread; name one with kind=threading, its angle= under 180 and its width= above 0 |
| words.rs | the thread has no length, no pitch, or is as deep as its shaft is thick; change the thread line |
| words.rs | the tool's apmx= is the deepest pass it takes; give it more than 0 mm, and enough for 200 passes at the most |
| words.rs | the machine has no axis along the bar; add its axis line |
| words.rs | that tool is no drill; name one with kind=drill |
| words.rs | the hole is no wider than the drill made it, so the boring bar has no metal to take; take this step out, or drill it narrower first |
