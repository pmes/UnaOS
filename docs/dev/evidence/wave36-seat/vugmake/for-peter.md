# Making a part from a drawing

Vug can now turn a design into a program for a machine tool, check it, and say what it did not check. Nothing has been cut or
printed yet: every figure here was measured on the computer.

## What can be made

**Milled, from a block or a plate.** Name the hole and its drilling follows it. Move the hole, make it wider, make the pattern five
holes instead of three, cut the pocket shallower: the program changes with the design, and nothing is typed twice. The same goes for
pockets, for slots, and for the outside of the part.

![Three holes and a deep ring](frames/02-three-holes.png)
![Five holes and a shallower ring; no machining line was touched](frames/02-five-holes.png)

**Turned, from round bar.** A stepped shaft, a bolt before its thread, a pulley with its groove. The end is faced, the bar is roughed in
steps, and one finishing pass goes along the outline. The keyway and the cross holes stay for the mill.

![A shaft turned from bar](frames/03-shaft-turned.png)

**Printed.** The body stands on the bed the way you say and is sliced. The bracket, the cam and the screw cap are sliced and checked.

![The bracket, one layer in ten drawn](frames/04-bracket-printed.png)

## On which machines

| Machine | Controller |
|---|---|
| Three-axis mill or router | LinuxCNC; grbl, one tool a program |
| Lathe, two axes | LinuxCNC only |
| Plastic printer | Marlin |

## What it stops

Press `q`. The program is drawn over the part, and it is cut on the computer: first into the block, then into the finished part. Anything
it would take off the finished part is refused, with the step, the move and the place.

![A pocket too wide for the plate](frames/01-pocket-too-wide.png)

It also refuses a drill that would go into the table, a fast move through metal, a tool in the lathe's chuck, a shoulder the lathe tool
cannot reach, and a layer that would be printed on air. Each refusal says what to change.

![A shaft held the wrong way round](frames/03-shaft-wrong-way-round.png)
![A cap that would be printed on air](frames/04-cap-in-the-air.png)

When a program passes, the window lists what was not checked. Those lines are part of the answer.

## The key

`q` shows the program over the part, and nothing else in Vug uses `q`. (`m` is the thread tool, and `k` stays "check the peak" on the study
screen.) It works in the modeller: close the study screen, a sketch or an open tool first.

## What a person still does by hand

- Chooses the tools, the feeds and the speeds, and types them. Vug does not know the metal.
- Types the machining lines into the document. There are no buttons for them yet.
- Clamps the work, sets the tools and sets zero. The holder, the spindle's nose, the lathe's turret and its jaws are not checked.
- Turns the part over for its other side. That is a second document.
- Cuts countersinks, threads and bored holes on the lathe, and cuts the finished piece off the bar.
- Decides what a printed part may hang over. Supports are not made.
- Waits, for a printed part: the document is sliced again at each edit, which takes half a second for the bracket and five for the cap.
