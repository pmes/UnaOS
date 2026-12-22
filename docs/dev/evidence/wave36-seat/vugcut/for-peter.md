# Keyways in shafts (SR1558, SR1559)

**What changed.** You can now cut a keyway into a shaft. You can also cut a slot, or a flat that stops part way along. Before this, the program refused all three.
You can cut the keyway in the middle of the shaft or run it out through the end. You can cut a second one into the same shaft.

**How it is checked.** The program computes the material removed exactly, and every test compares it with the textbook formula for a keyway: the rectangle minus the round part above it. They agree to 12 digits.
The keyed shaft also leaves as STEP and comes back with the same volume, bit for bit. Everything the program could already build comes out bit for bit the same as before.

**What it cannot do yet.**
- A keyed shaft cannot be stress-tested yet. A keyway's walls meet the round surface at about 80 degrees, and the mesher only takes edges of 90 degrees or more. If you ask for the study, the program says so in plain words: "this part can be modelled and exported but not yet studied". The mesher fix has been handed to the mesher's own work.
- A slot with walls pointing at the shaft's centre already meshes and studies, about 22 seconds for 27,000 elements. Its highest stress is at the shoulder fillet, not at the slot.
- A cross hole through the shaft, and a keyway with round ends, are still refused. The way to build them exactly is worked out and written down. They come next, after the mesher work.
- A real keyway has a small radius at its bottom corners. That radius cannot be added yet, and it is on the list.

**Also new (SR1561).** You can chamfer the whole outline of a rounded pocket, block or boss in one go. Before, you could only round it. The volumes match the formulas. Stress-testing a part chamfered this way has not been tried yet.

**Pictures.** `frames/keyway-closed.png`, `frames/keyway-runout.png`, `frames/radial-slot-study.png`. None of them shows a keyed shaft studied, because it is not.
