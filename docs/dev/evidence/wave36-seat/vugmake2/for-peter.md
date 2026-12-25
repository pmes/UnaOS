# More of the part, made from the drawing

Vug could already drill, mill, turn and print from a design. Now it can finish more of the part itself: both sides of it, the heads of its
holes, its chamfers, the hole down a turned part, a thread, and the cut that takes it off the bar. Nothing has been cut yet: every figure
here was measured on the computer.

## Nothing runs unchecked

Helm, the part that decides whether a machine may move, now takes only a program that was checked, and only for the drawing as it stands.
Change the drawing and the old check is refused: "the document changed since the check; check it again". What the check did not look at is asked
about every time, and only you can answer it. No window sends a program to a machine yet, so this is the lock, ready before the door.

## The holder and the spindle

State the shape of the tool's holder and of the spindle's nose, and they are held against the clamps and the metal too.

![The holder would touch the plate before the cut is done](frames/02-holder-meets-the-plate.png)
![The spindle's nose would strike the clamp](frames/02-nose-meets-the-clamp.png)

If you say where a tool's cutting edges end, a short tool may work deep in a wide pocket, where its shank has room.

## Both sides of a part, in one document

A line says how the part is set down again, and what comes after it is cut there, on another machine if you name one. The second side starts from
what the first one really left.

![A flange, drilled from one side, its seats cut from the other](frames/03-flange-two-sides.png)
![A shaft turned on a lathe, then its keyway milled](frames/03-shaft-and-keyway.png)

## Countersinks, counterbores and chamfers

Each is cut from its feature, with its own tool. A tool of another angle is refused with both angles.

![Three countersinks, a counterbore and two long chamfers](frames/04-plate-rims.png)

## On the lathe

**The hole down the middle** is drilled, then bored to the drawing.

![A bushing, drilled and bored](frames/05-bushing.png)

**A thread** the drawing names is cut on the outside, pass by pass. The depth, 0.6134 of the pitch, is a figure recalled from the ISO profile
and not looked up: try a nut or a gauge on the first one. It needs a lathe whose controller reads how the spindle turns; the program's first line says so.

![A stud: turned, threaded, and cut to a stub](frames/05-threaded-stud.png)

**The part is cut off its bar**, last, right through or to a stub as thick as you say.

![The bushing cut off](frames/05-bushing-off.png)

## How near the drawing

What each step takes off, against the drawing's own figure:

| Step | Off by |
|---|---|
| Holes and seats of the flange | 0.06 and 0.04 percent |
| Three countersinks | 0.2 percent |
| A counterbore | 0.5 percent |
| Two long chamfers | 2.3 percent |
| A narrow chamfer round a hole | 3.5 percent |
| Bored holes | 0.03 to 0.06 percent |
| The parting cut | 0.15 percent |

The larger ones are small cuts, measured on a grid that is coarse for them.

## What a person still does by hand

- Chooses the tools, the feeds and the speeds, and types the machining lines. There are still no buttons for them.
- Runs the sides in their order. Vug says which side is taken to have been run; it cannot know that it was.
- Sees to the holder, the turret and the jaws on a lathe: only a mill's holder is checked.
- Cuts threads inside a hole, turns the other end of a part on the lathe in a second document, and dresses the stub.
- Waits for two of the 45 kept parts: a hand wheel and a bend with a drain take about half a minute to lay out, and that cannot be stopped.
