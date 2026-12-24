# Before a real machine runs one of these

Nothing here has moved a machine. In this order:

1. **Helm does not ask for a checked program.** Helm's gate takes any `Program`; it does not know whether `verify` passed it (owed
   HELM-CHECKED). Until it asks for a `Checked`, a person must see "checked:" in the window for the very program that is sent. Do this
   before anything else here.
2. **Air first.** Zero set 50 mm above the work, spindle off: watch the whole program for reach, for the clamps and for the way it goes.
   Compare the run's time with the window's "at most".
3. **Clamps and holder.** Name every clamp with `fixture`; one that is not named is not checked. Measure the holder against the deepest cut by hand
   (owed MAKE-HOLDER).
4. **`setup under=`.** Measure what is free under the stock before writing the figure. The program will use it.

## Mill

5. The plate of `parts/02-three-holes.vug` in wood or plastic. Measure the outside (80 by 50), the ring (24 wide, 6 deep) and the holes' places.
   The outside should come out 0 to 0.04 mm over, never under.
6. A contour that starts in metal with a tool not said to cut at its centre now goes down at a slope. Look at the first one.
7. grbl takes no tool change: one tool a document there.

## Lathe

8. **Radius, not diameter.** The first line is `G21 G90 G18 G8 G95 G97 G40`. LinuxCNC stays in radius mode (G8) after the program ends:
   see that the machine's own start-up line sets the mode it should have, or the next hand-written program runs at twice or half its depth.
9. **Which way the spindle turns.** The program says M3. A tool in a rear turret may want M4. Look before the first cut.
10. **Zero.** X is where the nose touches a diameter, as a radius; Z where it touches the finished face. The nose is allowed for in the
    path: no tool-nose compensation at the controller, and the radius in the document must be the tool's.
11. The jaws are taken to end where `setup chuck=` says. If they stand out past the held length, add that to the figure.
12. The shaft of `parts/03-shaft-turned.vug` in aluminium. Measure 16 and 24 mm across and the shoulder at 30. The corner at its foot keeps the nose's
    round, 0.17 mm at most.

## Printer

13. The first layer of `parts/04-bracket-printed.vug`, then the whole. Weigh it: 11.3 cm3 of plastic is what the program lays.
14. The holes across the layers have roofs with nothing under them, up to 25 mm2 in a layer. See whether they hold.
15. `parts/04-cap-printed.vug`: does a real M30 bolt go in?

## At the desk

16. A document that prints slices the body at every edit: 0.5 s for the bracket, 4.5 s for the cap, on this machine. A contour on a body
    meshes it at every edit, up to 0.4 s on the kept parts.
17. The check of the hand wheel spends 8 s in meshing alone, which can neither be forecast nor stopped.
