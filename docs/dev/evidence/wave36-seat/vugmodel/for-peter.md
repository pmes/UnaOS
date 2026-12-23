# Ten ordinary parts

I drew ten parts a person would make in their first month, the way they would first draw them. At the start most were refused somewhere.
All ten now build as first drawn. The full list, with the program's own words, is `gaps.md`.

**Builds as first drawn**
- **Flanged bearing housing** with a stepped bore, a circlip groove, four bolts and four ribs sloping up to the boss.
  `frames/01-bearing-housing.png`
- **Bracket** with rounded corners, four holes and a gusset. New: the gusset may be drawn right into the corner, over the inside round. It
  used to have to be pushed a few millimetres into the metal. `../vugten/frames/02-bracket.png`
- **V-groove pulley** with hub, keyway, set screw, a chamfered bore and rounded lips on the groove. `../vugcone/frames/03-pulley-rounded.png`
- **Hex bolt** with its crown, a rounded neck, a chamfered tip and, new, an M10 thread, shown the way a drawing shows it.
  `../vugthread/frames/04-hex-bolt.png`
- **Pipe elbow** with a bend or a mitred corner. New: a flange goes straight onto a mitred leg, or slides along it.
  `../vugten/frames/06-mitred-elbow.png`, `frames/06-pipe-elbow.png`
- **Gearbox cover** with its pocket, gasket groove, bolt holes, bored boss and two sloped ribs. `frames/07-gearbox-cover.png`
- **Hinge leaf** with three countersunk M3 screws and rounded corners. New: a countersink may also run into a hole beside it.
  `frames/08-hinge-leaf.png`
- **Tapered handle**, round or flat-sided. New: a lanyard hole goes across it, and the rim of its butt end can be rounded.
  `../vugten/frames/09-round-handle.png`, `../vugten/frames/09-tapered-handle.png`
- **Snap-fit clips** on a lid. New: the foot of each clip is rounded on all four sides at once, which is where a clip breaks.
  `../vugten/frames/10-snap-clip.png`

- **Grip knob**, turned, its rim rounded, then finger grooves cut down its side. New: it builds as first drawn; it used to have to be drawn
  another way. `../vugtorus/frames/knob-as-first-drawn.png`

**Threads are a note, not metal.** Point at a shaft or a hole and press `m`. The program offers the standard size that fits, and Enter takes
it. It draws two thin lines and writes "M10 x 1.5" beside them. If the shaft or hole is the wrong width, it tells you the width it needs. The
file you send to a shop shows a plain shaft, so tell them the thread. The sizes are from my memory of the standard table; check one before you
order a tap. New: a fine pitch the size does not have is refused, and the program lists the ones it has. That list too is from memory, so
check it the same way. A fit class such as 6g is now drawn beside the size.

**Keys added for these parts**

| key | what it does |
|---|---|
| `m` over a shaft or a hole | notes a thread: Enter for the size offered; `M8x1` for a fine one; `M8,20` for 20 mm of it from the end you point at |
| `,` while pulling | type the distance, a comma, then the taper in degrees: `20,1.5` |
| `g` over a hole, pocket or boss | repeats it: `4,20` is four at 20 mm; `4,20,3,15` makes three such rows, 15 mm apart |
| `v` in a sketch | keeps the outline; draw the path in a new sketch, press `v` again, and the outline is swept along it |

**Still refused, in plain words**
- **A strength study of eight of the ten.** Only the bracket and the hinge leaf can be studied today. The others model and export, and the
  study names the edge or face it cannot take. This is now the largest gap.
- A hole drilled across a rounded rim from the side. (Cuts down through a rounding build now: `../vugtorus/for-peter.md`.)
- A collar whose end runs across a hole drilled at a slant. (Over a side hole, half over it, or up to a mitre it builds now:
  `../vugtorus/for-peter.md`.)
- Rounding a corner where the walls lean, or where a straight side runs into a curved one at an angle.
- A thread you could print.

**New since then: three things you no longer have to work around**
- **Rounds that meet at a corner.** The top of a block, a pocket's mouth, a pocket's floor with square corners, or just two or three sides of a
  post's foot: point at the edges and round them. They meet in a clean line at the corner, as a cutter would leave them. Such a part can be
  modelled and sent to a shop, but not yet studied for strength; the program says so. `../cadjoin/frames/block-top.png`,
  `../cadjoin/frames/l-post.png`
- **Round the end last.** A handle's or a shaft's end can be rounded after the hole or keyway is cut. If the round is too large, it tells
  you the size to stay under. `../cadjoin/frames/handle-butt-last.png`
- **Two rods end to end are one rod.** There used to be a stray ring where they met.

A round that would run into a low hole in the wall is refused now. It used to be built wrongly, without a word.

**The trap when typing a document by hand is gone.** A fillet that named the part as it was before a later cut or hole used to be left
out with nothing said. It is now refused at its line, with the word to write instead. A cut that misses the part, or a boss wholly inside
it, is refused too: it used to do nothing in silence.

**How it is checked.** The volume of each new shape matches the formula you would use by hand, to 12 digits. The parts drawn before this
work come out exactly as they did.
