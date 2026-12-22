# Keyways in shafts (SR1558, SR1559)

**What changed.** You can now cut a keyway into a shaft. You can also cut a slot, or a flat that stops part way along. Before this, the program refused all three.
You can cut the keyway in the middle of the shaft or run it out through the end. You can cut a second one into the same shaft.

**How it is checked.** The program computes the material removed exactly, and every test compares it with the textbook formula for a keyway: the rectangle minus the round part above it. They agree to 12 digits.
The keyed shaft also leaves as STEP and comes back with the same volume, bit for bit. Everything the program could already build comes out bit for bit the same as before.

**What it cannot do yet.**
- A flat that stops part way along a shaft cannot be stress-tested yet. It leaves a corner of about 34 degrees, and the mesher takes 36 or more. The program says so in plain words. A cut wider than half the shaft is refused the same way.
- A slot with walls pointing at the shaft's centre already meshes and studies, about 22 seconds for 27,000 elements. Its highest stress is at the shoulder fillet, not at the slot.
- A cross hole through the shaft, and a keyway with round ends, are still refused. The way to build them exactly is worked out and written down. They come next, after the mesher work.
- A real keyway has a small radius at its bottom corners. Along the keyway's length you can add it now (SR1573), and a radius of 1 mm can be stress-tested. At the keyway's two ends it cannot be added yet.

**Also new (SR1561).** You can chamfer the whole outline of a rounded pocket, block or boss in one go. Before, you could only round it. The volumes match the formulas. Stress-testing a part chamfered this way has not been tried yet.

**New (SR1571): a keyed shaft can now be stress-tested.** The mesher's own work now takes the 80 degree edges of a keyway. The SR1520 shaft with its keyway meshes and solves in about 20 seconds. Pulled with 1 kN, the stress away from the keyway is 4.973 MPa, and force over area by hand gives 4.974.
The highest stress is at the shoulder. The stress in the sharp bottom corner of the keyway is not a number to trust: it keeps growing as the mesh gets finer, as it does in any perfectly sharp corner. A real keyway has a small radius there; see below. For now the screen does not warn about the keyway corner when the peak is somewhere else.

**Pictures.** `frames/keyway-closed.png`, `frames/keyway-runout.png`, `frames/radial-slot-study.png`, and the keyed shaft studied: `frames/keyed-shaft-study.png`.

# Holes in one step (SR1560)

**What changed.** You can now put a hole in a flat face with one line in the document, or one key on the screen. Press `b` over the face, type `6.6` or `M6`, and press Enter. Add a comma and a depth if the hole should not go all the way through.
In the document you can also give the hole a counterbore (a wider, flat-bottomed step for a screw head) or a countersink (a cone for a flat head).
If you type a thread size, the program picks the clearance hole from the ISO 273 table. Those numbers are from memory and have not been checked against the standard, and the program says so next to the number.

**How it is checked.** The material removed matches the textbook formula to 12 digits for every kind of hole. That includes holes that run over an edge or into each other. A plate with all three kinds leaves as STEP and comes back with exactly the same volume.
A plate with a hole, held at one end and pulled at the other, is the classic stress test. The program gives 3.17 times the average stress at the edge of the hole. The handbook figure is 3.14.

**What it cannot do yet.** A hole into a round face, and a countersink that runs over an edge, are refused in plain words. The bottom of a blind hole is flat; the drill's point is not drawn.

**Pictures.** `frames/plate-three-holes.png`, `frames/hole-typed.png`, `frames/hole-refused.png`, `frames/plate-hole-tension.png`.
