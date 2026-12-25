# Before a real machine runs one of these

1. **COMSCAN-VERDICT-SEALED is owed, and comes first.** Helm's pass is a value with open fields: code in Comscan can write one by hand without asking
   Helm. 34 places in Comscan do, all of them tests (32 under `tests/`). Until the pass is sealed as the check is, read what sends a program before
   trusting the lock.
2. **No window arms a program yet** (owed VUG-ARM-BUTTON), so the gate has been run by tests alone. Its first real use: change one figure of the document after
   the check and see the refusal.
3. **Air first.** Zero set 50 mm above the work, spindle off, the whole program. The list in `../vugmake/for-bench.md` still stands: radius mode on the lathe, which way
   the spindle turns, where the jaws end, what is free under the stock.

## Mill

4. **Holder.** Measure the holder and the nose with calipers and write the widest figures, not the catalogue's. Run
   `parts/02-holder-checked.vug` in air and look at the gap where the tool is deepest. The check wants about 1.3 mm with a 6 mm tool.
5. **Two sides.** `parts/03-flange-two-sides.vug`: the window says where zero is after the turn. Set it, then measure how far the seats stand from the
   holes. Nothing stops the second side being run first (owed SIDES-IN-ORDER).
6. **Chamfering tool.** Measure its flat point: a figure 0.1 mm wrong moves a countersink 0.05 mm deeper or shallower. A scrap plate with
   `parts/04-plate-rims.vug`: measure the countersinks across (12.6) and the chamfers' width (1.5 each way).

## Lathe

7. **Boring bar.** `dmin=` is the maker's least hole. Send the bar into the drilled hole by hand once, and look at its back.
   Zero in X is where the nose touches the bore, as a radius.
8. **Drill.** It must stand on the centre line; the program goes to X0. Zero in Z is its point.
9. **Parting.** Zero in Z is the blade's corner on the chuck's side. Which corner your blade is set by is the first thing to look at: the other one
   puts the cut a blade's width into the part or away from it. Leave a stub the first time. What catches the part is not checked.
10. **Thread. A machine without an encoder on its spindle cannot cut a thread**: the passes would not meet. Before cutting:
    - see that the controller has the spindle's position, not only its speed;
    - run `parts/05-threaded-stud.vug` in air; every pass must start at the same place in the spindle's turn;
    - see that the second G33 of each pass, which lifts the tool out, follows the first without waiting for the spindle again. I believe LinuxCNC
      does this for two that touch, and have not seen it;
    - do not change the speed or press feed hold in a pass;
    - see which hand it gets. With M3 and the tool in front it should be right-handed;
    - try a nut. The depth, 0.6134 of the pitch, is recalled, not looked up.
11. A pass is 0.25 mm deep at the most in that document (`apmx=`). For steel, less.

## Owed

COMSCAN-VERDICT-SEALED; VUG-ARM-BUTTON; BREP-MESH-STOP (two kept parts take about 30 s to mesh, which cannot be stopped); MAKE-HOLDER-LATHE (a lathe's
holders, turret and jaws); MAKE-TURN-ROUND (the other end of a part, turned in the same document); SIDES-IN-ORDER; MAKE-HEAD-NOTE (a drill's note says
that a counterbore is still to cut also where a later `pocket` cuts it: two tests pin the sentence); buttons for the machining lines (item 6, not begun).
