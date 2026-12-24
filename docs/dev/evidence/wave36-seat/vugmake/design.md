vugmake STEP 1: what Make does today, what a person misses first, and four items. Waiting for MEASURE. No product code written; tree clean at e5d41e098.

Read: every file the brief names, whole; make_core's src whole; the last forty Make/Helm/Comscan ledger rows. Not whole: handlers.md (995 KB; its sections 1-2 as far as BP-handlers-12), and make_core's tests by name only, as the brief says. "Ran" below means a throwaway crate in scratch, on a 40 x 20 x 10 plate with a hole.

(a) WHAT MAKE CAN DO TODAY
1. Mill, 3 axes: drill with pecks, contour a closed outline, pocket with islands, face a rectangle, clear a pocket's corners with a smaller tool.
2. A pocket enters by a ramp or a helix, or refuses. A contour does not: ran, a flat end that is not said to cut at its centre is fed straight down into uncut stock (70.8 mm3 under it), and nothing objects.
3. Print: a list of triangles to walls and infill for Marlin. No supports, and no word when a layer hangs in the air.
4. Lathe, laser, plasma: a machine may be called one; no operation exists. LaserCut and PrintLayers refuse as not built.
5. The operation is on a feature in name only. The document types its points, outline, top and depth again. Ran: the hole goes from 8 to 12 mm and the program does not change.
6. `slice` in a document takes its triangles typed in the text; it cannot name the body.
7. Replay generates a program and checks nothing. `review` checks travel, feed, clamps and fast moves through stock. In production code nothing outside make_core calls either `review` or `simulate`; only tests do.
8. Nothing compares a program with the part. Ran, each gave a program with no refusal, from replay and from review: a pocket across the whole plate, a hole where the model has none, a drill 30 mm below the stock's floor, a cut 65 deep with a tool 50 long.
9. Text for grbl, Marlin and LinuxCNC, read back. grbl 1.1 has no tool change, so a two-tool job is said only by LinuxCNC.
10. The Vug window neither draws a toolpath nor makes an operation, and none of the kept .vug parts holds a machine or an operation.

(b) WHAT A PERSON MISSES FIRST
- Mill (flange, bracket, gear, cam): to say "drill these holes, cut this pocket, cut round this outline" and have it follow the model; then to be told when the cut would spoil the part. After that: holes on a second side (a second setup), the 5 mm keyway's own cutter, and clearing metal outside an outline when the stock is wide.
- Lathe (shafts, pulley, knob): everything.
- Printer: to say "print this body", and to be told which layer hangs in the air.

(c) FOUR ITEMS, IN THIS ORDER

ITEM 1, SR1955: NO PROGRAM THAT SPOILS THE PART.
Solved: make_core `verify(program, machine, part triangles, limits)` gives a `Checked` program or a refusal. Exact, by arithmetic: the tip never below the stock's floor; never deeper than the tool is long; travel, feed and clamps by the existing `check`; a tool that does not cut at its centre never fed straight down into metal. By the existing `simulate`, run a second time with the FINISHED PART as the stock: whatever that removes is a gouge, named by move and by place. It also says what is left on. Contour gets the pocket's ramp when its start is in metal. Replay runs the arithmetic at once; the simulation is a doc_core call under the caller's limits, like `solve_study`, because replay runs at every edit. The window draws the path over the part.
Held to: removed volume against stock less part, by brep_core's closed form; path length and time by a second sum in the test; planted gouges of several depths. The simulation sees no finer than its cell; I will measure the smallest gouge it catches and the refusal will say the figure. It is not a proof below that.
Refused: anything it cannot check, for size or for a tool it has no shape for. The holder and spindle nose are not modelled: said, not checked.

ITEM 2, SR1957: THE OPERATION FOLLOWS THE FEATURE.
Solved: `drill on=<hole or pattern>`, `pocket on=<cut>`, `contour on=<body>` with no points, outline, top or depth typed: they come from the feature at replay, a pattern's every hole and a drill's point included. The typed forms stay, byte for byte. Round outlines are flattened on the side that leaves metal, by at most the stated chord.
Held to: change the hole, the pattern's count or the cut's depth, and the program's own holes and depth follow, read back from the moves; item 1 passes on the plate with three holes, the flange, the link and the gear's bore; a wrong drill size is refused with both sizes.
Refused: a feature that does not face up ("turn the part over: that is a second setup"), a slot narrower than the tool, a counterbore or countersink without its tool, sloped or rounded faces.

ITEM 3, SR1959: TURN A SHAFT.
Solved: `turn on=<revolve>`: face, rough in steps, one finishing pass, from round bar, for LinuxCNC. New: a turning tool with a nose radius and its two edge angles, a stated chuck length no tool enters, and one new `Move` that says radius mode and the X-Z plane aloud, since a lathe that assumes diameters would cut twice as deep. Tapers and rounds go as short straight moves within a stated chord, with the nose radius allowed for.
Held to: removed volume against bar less shaft, by Pappus and by brep_core; no point of the nose or the edge inside the profile, by an independent distance in the test; the stepped shaft r 12 to r 8, the bolt blank, the pulley's outside.
Refused: a shoulder that faces the chuck ("turn it round: a second setup"), a groove the tool's angle cannot enter, a bar too thin, boring, threads, parting off. grbl and Marlin refuse a lathe program.

ITEM 4, SR1961: PRINT THE BODY.
Solved: `slice on=<body>` with no triangles typed: the body is meshed within a stated chord and set on the bed. Each layer is held against the one below.
Held to: laid-down plastic against the model's volume, layer by layer; the bed's size; time by a second sum; the bracket, the cam and the screw cap.
Refused: a layer that starts in the air, or overhangs past a stated angle, with its height and what to do (turn the part, or split it). Supports and bridges are not built.

For each item: its own revertable commit, go-reds, a frame of the path over the part, first and last twenty lines.

STAYS BY HAND after all four: choosing tools, feeds and speeds; setting zero; clamping; a second setup (one machine and one side per document, so a shaft's keyway is a second document); the window's keys for making an operation (lines are typed). And Helm does not yet demand a `Checked` program: that edit is in helm, not mine.

THREE THINGS I NEED FROM YOU
1. A through hole. The brief says never below the stock's floor, but a 118 degree point must pass a 6 mm hole's floor by 1.8 mm to clear it. I propose to keep the rule strict: the document's stock is thicker than the part underneath, or the drilling is refused saying by how much. Agreed?
2. Pins. Item 1 will turn a contour's program only where its start is in stock; I have not worked out which existing tests that touches. I will send old and new before the commit.
3. Nothing is needed from geom_core, brep_core or step_core as far as I can see now.

ALIGN: (a) Vug, CODEX 2 and 5: computes the path; Helm gates, Comscan sends. (b) Capability in make_core (no_std); callers today are doc_core, which both Vug faces link through vugface_core, and Helm. Face-only: none; drawing is in vugface_core. (c) BP-vug-1, 2, 4 kept (f64, the caller's Tol, pure); 3 strengthened (the operation reads its feature); 6 kept (new words refuse by name in an older build, version 1); shape-2, handlers-4, handlers-7 kept. Extends `check`, `simulate`, `rings`, `ramp_entry`, `slice`; no second offset, simulator, slicer or writer. No lock, no I/O. (d) LAWS 3, 4, 5; R104, R131, R143.

--- VERDICT (main) ---
MEASURE: PASS items 1-4. under=<mm> names what lies under the stock (tip may pass the floor by at most that, nowhere else; none = strict refusal saying how much + name it). Pins old/new first. Item1: Checked only by verify (pinned), carries NOT-checked words, faces show it; cell+smallest gouge measured, planted just under/over pinned; second sim cost on largest kept part, forecast, refusal past limits; replay arithmetic no measurable time (state); contour start in air same bytes (digest named). Item2: typed forms byte for byte (named digests); on= survives upstream edits; vanished feature refused naming it; pattern order stated/stable; flattening leaves metal pinned inside+outside round. Item3: mode, plane, units, nose radius in first lines; verify holds lathe: chuck, no rapid into bar, no cut past centre line, edge angles; no CSS: stated rpm + feed per turn; say what person must set; only LinuxCNC. Item4: air/overhang figures person can change; refusal names first layer height + how much hangs; plastic vs volume within stated share, per layer. All: nothing sent, no port. Helm not demanding Checked = first item in for-bench.md
