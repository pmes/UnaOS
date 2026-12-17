# More CAD work: what was missing, what now works (vugnext, SR1520-SR1525)

## First, what could you not make?

Three real parts were drawn in the CAD program and pushed until each one stopped:

- An L bracket with two bolt holes and a rounded inside corner. It could be made and stress-tested.
- A box enclosure with 2 mm walls, rounded corners and a lip for its lid. It could be made, by drawing the inside by
  hand. Its inside floor could not be rounded, and its thin walls could not be tested.
- A stepped shaft with a chamfered end and a rounded shoulder. It could be made. A keyway or a cross hole could not.
  Testing it gave a useless peak at the sharp shoulder, and the rounded shoulder that fixes that could not be tested at all.
- None of the three could be saved in a file another program reads.

The three most useful fixes were built, in this order.

## 1. Rounded and chamfered edges can now be tested

The stress test now handles the curved surfaces a chamfer or a rounded edge makes: cones and doughnut-shaped tori. The
shaft with its rounded shoulder now gets a real peak stress in the rounded part: 72.9 MPa. A textbook chart puts that
factor at about 1.85 to 2.0 for this shaft (from memory, not checked against the book). The test gives 2.0, at the top
of that range.

Pictures: frames/01-shaft-sharp-shoulder.png (sharp shoulder: "not a reliable number"),
frames/02-shaft-filleted-shoulder.png (rounded shoulder: 70.7 MPa on the screen's own mesh, factor of safety 3.3).

- A sphere-shaped face still cannot be tested. It is refused by name, and the reason is written down.

## 2. A part can leave the program

Type `:` then `export part.stl` (for a 3D printer) or `export part.step` (for other CAD programs). The file is written
next to your design.

- The screen says the format and that it is in millimetres.
- If the file already exists you are told once; the same export again replaces it.
- A failed write leaves nothing half-written.
- Each part was checked: the STEP file reads back to the same volume, and the STL is closed with no holes.

Picture: frames/04-export-written.png.

## 3. A rounded pocket, box or boss can have its edge rounded all the way round

Rounding a whole outline of straight runs and rounded corners now works in one step: the floor of a rounded pocket, the
bottom of a rounded box, the base of a rounded boss. Each was checked to the exact volume. The enclosure's floor is
rounded in frames/05-enclosure-floor-filleted.png.

## Still not built

- Chamfering such an outline (rounding works).
- Cutting into a curved surface: a keyway, a cross hole, a slot that stops part way.
- A shell command (make the box hollow with 2 mm walls in one step).
- Testing 2 mm walls: the mesh for the test does not form, and it gives no warning of the time it takes before it fails.
- A part made of two materials, such as a steel pin in an aluminium lug. It is designed but not built, and needs two
  more pieces of work.
- No fatigue figure exists for any material, so fatigue stays out.
