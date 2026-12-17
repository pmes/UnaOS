# Hollowing a part in one step (vugshell, SR1551-SR1555)

## What is new

- A part can be hollowed to a wall thickness in one step. Point at the face that should be open, press `w`, type the wall
  (for example 2) and press Enter. The box becomes a tray with 2 mm walls and floor, its rounded corners kept round on
  the inside too. Pictures: frames/01-box.png, frames/03-shelled.png.
- The document keeps it as one line, `shell sh0 on=box t=2 open=[extrude cap_end 0 0]`, so changing the box later
  changes the tray with it. Undo gives the box back exactly.
- If the wall cannot be made, the screen says why in a sentence you can act on, and the part is left alone: "the rounded
  face ... has radius 5.000 mm; a 5.000 mm wall leaves nothing inside it: use a wall under 5.000 mm". The same happens
  for a wall that would be too thin somewhere ("the wall between ... is 3.000 mm thick ...; a 2.000 mm shell needs more
  than 4.000 mm there"). Picture: frames/04-shell-refused.png.
- The hollowed part is the same part you would draw by hand: the enclosure made by hollowing matches the hand-drawn one
  to the last two digits a computer keeps, and it saves to STEP and reads back exactly.
- The hollowed enclosure was stress-tested end to end. The screen first says what the test will cost, then gives the
  answer: peak 21 MPa, about 13 times below the point where the aluminium would bend for good.
  Pictures: frames/05-shelled-enclosure-forecast.png, frames/06-shelled-enclosure-studied.png.
