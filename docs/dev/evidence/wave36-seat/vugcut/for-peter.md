# Keyways in shafts (SR1558, SR1559)

**What changed.** You can now cut a keyway into a shaft. You can also cut a slot, or a flat that stops part way along. Before this, the program refused all three.
You can cut the keyway in the middle of the shaft or run it out through the end. You can cut a second one into the same shaft.

**How it is checked.** The program computes the material removed exactly, and every test compares it with the textbook formula for a keyway: the rectangle minus the round part above it. They agree to 12 digits.
The keyed shaft also leaves as STEP and comes back with the same volume, bit for bit. Everything the program could already build comes out bit for bit the same as before.

**What it cannot do yet.**
- A flat that stops part way along a shaft cannot be stress-tested yet. It leaves a corner of about 34 degrees, and the mesher takes 36 or more. The program says so in plain words. A cut wider than half the shaft is refused the same way.
- A slot with walls pointing at the shaft's centre already meshes and studies, about 22 seconds for 27,000 elements. Its highest stress is at the shoulder fillet, not at the slot.
- A cross hole through the shaft, and a keyway with round ends, are now built (SR1562, below).
- A real keyway has a small radius at its bottom corners. Along the keyway's length you can add it now (SR1573), and a radius of 1 mm can be stress-tested. All the way round, see below (SR1601).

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

**What it cannot do yet.** A countersink that runs over an edge is refused in plain words. A hole into a round face is now built (below). The bottom of a blind hole is flat unless you ask for the drill's point (SR1603, below).

**Pictures.** `frames/plate-three-holes.png`, `frames/hole-typed.png`, `frames/hole-refused.png`, `frames/plate-hole-tension.png`.

# Holes across shafts (SR1562)

**What changed.** You can drill across a shaft: straight through the middle, off to one side, or at a slant. You can also cut a keyway with round ends, the kind an end mill leaves. Both were refused before.
In the document it is the same one line as any other hole. On a round face you give the distance along the shaft and the angle around it. On the screen, point at the shaft and press `b`.
A counterbore works there too. Several holes can cross inside the shaft, as long as they are not the same width.

**How it is checked.** The edge where the hole meets the shaft is computed exactly, not approximated. The material removed matches the textbook formula for 90 different holes, from very thin to nearly as wide as the shaft. The part leaves as STEP and comes back with exactly the same volume. Nothing you could already build has changed.

**What it cannot do yet.**
- These parts cannot be stress-tested yet. The program says "this part can be modelled and exported but not yet studied". The mesher has to learn the new edge first.
- A hole as wide as the shaft, or one that breaks out through its side, is refused.
- A countersink in a round face is refused; use a counterbore.
- If you cut a keyway into the mouth of a hole that is already there, it is refused. A hole drilled into the floor of a keyway works.

# Rounded corners in keyways and pockets (SR1601), and the drill's point (SR1603)

**What changed.**
- A keyway can now have its small radius all the way round the bottom, ends included. You round the cutting shape first, then cut.
- The bottom corners of a pocket can be rounded or chamfered, together with its upright edges.
- A blind hole can end in the drill's point. Add `tip=118` to the hole. The depth you give is still the depth at full width.

**How it is checked.** Volumes match the formulas, and the parts leave as STEP and come back with exactly the same volume.

**What it cannot do yet.**
- Rounding the end corners after the keyway is already in the shaft is refused. Round the cutting shape first.
- Parts with these corners, or with a drill's point, cannot be stress-tested yet. For a hole, leave the point out and it can be.
- A countersink that runs over an edge is still refused. It needs as much work as the cross hole did, so it is written down and not started.

**Picture.** `frames/shaft-cross-keyway.png`: a shaft with a round-ended keyway, a counterbored cross hole and a pointed hole.
