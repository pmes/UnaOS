# Ten ordinary parts

I drew ten parts a person would make in their first month, the way they would draw them. Most were refused somewhere. Eight now build
in full. Two build another way round, said below. The full list of what was refused, and why, is `gaps.md`.

**Builds in full**
- **Flanged bearing housing** with a stepped bore, a circlip groove, four bolts and four ribs sloping up to the boss.
  `frames/01-bearing-housing.png`
- **V-groove pulley** with hub, keyway, set screw and a chamfered bore. New: the keyway runs through the chamfer, and the lips of the
  groove can be rounded. `../vugcone/frames/03-pulley-rounded.png`
- **Hex bolt blank** with a chamfered tip, a rounded neck and, new, the 30 degree crown on its head. No threads.
  `../vugcone/frames/04-bolt-blank-full.png`
- **Pipe elbow** with straight legs and bolted flanges. New: the path may have a sharp corner, mitred like a picture frame, and a flange's
  sketch no longer has to be turned to match the pipe. `frames/06-pipe-elbow.png`, `../vugcone/frames/06-mitred-elbow.png`
- **Gearbox cover** with its pocket, gasket groove, bolt holes, bored boss and two sloped ribs. `frames/07-gearbox-cover.png`
- **Hinge leaf** with three countersunk M3 screws and rounded corners. New: a countersink may run over the edge of its face, where the
  program used to refuse it. `frames/08-hinge-leaf.png`
- **Tapered handle.** An extrude can lean its walls, in or out; the same word gives a moulded part its draft.
  `frames/09-tapered-handle.png`
- **Snap-fit clips** on a lid, one drawn and one mirrored. New: the foot of each clip is rounded, front and back, which is where a clip
  breaks. All four sides at once is still refused. `../vugcone/frames/10-snap-clip-full.png`

**Builds another way round**
- **Bracket** with a gusset, rounded corners and four holes. Draw the gusset a few millimetres into the bracket. If its edge only
  touches the inside round, it is refused. `frames/02-bracket.png`
- **Grip knob.** Draw the grip as a lobed outline and round the top. Finger grooves cut through a rim that is already rounded are
  refused, because that edge has no exact formula. `frames/05-knob.png`

**Three new keys**

| key | what it does |
|---|---|
| `,` while pulling | type the distance, a comma, then the taper in degrees: `20,1.5` |
| `g` over a hole, pocket or boss | repeats it: `4,20` is four at 20 mm; `4,20,3,15` makes three such rows, 15 mm apart |
| `v` in a sketch | keeps the outline; draw the path in a new sketch, press `v` again, and the outline is swept along it |

**Still refused, in plain words**
- A round hole across a round taper, such as a lanyard hole through a round handle.
- A strength study of a part with a flat cut across a round or tapered face: the housing, the cover, the pulley, the bolt and the mitred
  elbow. They model and export. The mesher has to learn those edges first.
- A flange straight onto a mitred leg. Draw the flange's length of pipe as its own short line and it works.
- Threads.

**The trap when typing a document by hand is gone.** A fillet that named the part as it was before a later cut or hole used to be left
out with nothing said. It is now refused at its line, with the word to write instead. A cut that misses the part, or a boss wholly inside
it, is refused too: it used to do nothing in silence.

**How it is checked.** The volume of each new shape matches the formula you would use by hand, to 12 digits. The parts drawn before this
work come out exactly as they did.
