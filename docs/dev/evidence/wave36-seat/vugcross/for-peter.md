# For Peter: what can be drawn now that could not, and what still cannot

## Built

![a pipe tee](frames/01-pipe-tee.png) ![a manifold block](frames/03-manifold-block.png)
![a shaft end rounded by half its radius, milled flat](frames/half-round-flat.png) ![an oil hole at a slant through a rounded edge](frames/oil-hole-rounded.png)

- **A pipe tee whose branch is as wide as its run**, and drillings as wide as the gallery they meet.
- **A shaft end rounded by half its radius** and cut right where the rounding begins.
- **A hole at a slant** through a rounded edge or into a bend.
- **A relief hole that comes close to a bend** and does not touch it.

## Two limits in plain words

- **A blind bore with a flat floor, drilled into a gallery of its own width.** Stop it at the gallery's middle, or well past it. If the floor stands closer than 3 thousandths of a millimetre to
  the middle, and not on it, it is refused.
- **A hole almost along a rounded edge.** Closer than 3 degrees to running along it, it is refused. Give it a steeper slant, or drill it square.

## Ten common parts, drawn before trying any

| part | what happened | the sentence, where it stopped | row |
|---|---|---|---|
| ![](frames/11-joint-cross.png) universal-joint cross | built as drawn | | SR1872 |
| ![](frames/12-lifting-eye.png) lifting eye | changed, then built | line 9: a round hole or bar square to a ring or a rounded edge must keep inside the rounding's full height, twice its radius: this one passes its top or its bottom; make it narrower, or move it toward the middle of the rounding or clear of it | SR1875 |
| ![](frames/13-hose-barb.png) hose barb | built as drawn | | SR1872 |
| shaft for a half-round key | **stops** | line 27: a round hole across a taper must pass wholly inside it: this one breaks out through the side or the point; make it narrower, or move it toward the axis | SR1874 |
| ![](frames/15-piston.png) piston | built as drawn | | SR1872 |
| ![](frames/16-connecting-rod.png) connecting rod | changed, then built | line 9: the body would be in 2 pieces, and a body is one piece; change it so that it holds together | SR1873 |
| ![](frames/17-spindle-nose.png) spindle nose | built as drawn, with its oil hole at a slant through the shoulder's rounding | | SR1872 |
| ![](frames/18-belt-pulley.png) timing-belt pulley | a name written whole, then built | line 31, below | SR1872 |
| ![](frames/19-banjo-bolt.png) banjo bolt | a name written whole, then built | line 41, below | SR1872 |
| valve body | **stops** | line 36: that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order | SR1819 |

**What was changed, the drawn line beside the changed one:**

| part | drawn | changed | why |
|---|---|---|---|
| lifting eye | `circle nk sketch=s2 centre=s2p2 r=8` | `circle nk sketch=s2 centre=s2p2 r=6` | the neck was wider than the ring is thick |
| lifting eye | `fillet root on=tip edges=[[edge [swept revolve tb] [operand 1 [swept extrude nk]]]] r=3` | left out | the edge between a ring and a neck cannot be rounded yet |
| connecting rod | `extrude small ..` on line 9, before `extrude web ..` on line 19 | the web first, then the small eye | the small eye hung in the air until the web was there |
| connecting rod | `fillet roots on=corners edges=[..] r=6` | left out | line 41: the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; leave it square, or, where the edge is already there before that cut, ease it first |
| connecting rod | `[edge [operand 1 [extrude cap_start 0 0]] [operand 1 [swept extrude se]]]`, and its other end | `[operand 0 [operand 0 [operand 0 [operand 0 [operand 1 ..]]]]]` round each | the short name fitted two edges |
| belt pulley | `edges=[[edge [operand 1 [extrude cap_end 0 0]] [operand 1 [swept extrude hb]]]]` | `edges=[[edge [operand 0 [operand 0 [operand 1 [extrude cap_end 0 0]]]] [operand 0 [operand 0 [operand 1 [swept extrude hb]]]]]]` | the short name fitted the hub's end and its foot |
| banjo bolt | `face=[operand 1 [swept extrude sh]]` | `face=[piece [..] [touch [..] [blend chamfer ..]]]`, whole in `parts/19-banjo-bolt.vug` | the groove parts the shank, and the thread is on the end piece |

**What a person was told where a short name fitted two.** Of the pulley, before: "the edge name [..] fits 2 edges of the body; pick the one you mean again". It did not say which two. Now:

> line 31, end: the edge name [edge [operand 1 [extrude cap_end 0 0]] [operand 1 [swept extrude hb]]] fits 2 edges of the body: [edge [operand 0 [operand 0 [operand 0 [operand 1 [extrude
> cap_end 0 0]]]]] [operand 0 [operand 0 [operand 1 [swept extrude hb]]]]] and [edge [operand 0 [operand 0 [operand 1 [extrude cap_end 0 0]]]] [operand 0 [operand 0 [operand 1 [swept extrude
> hb]]]]]; write the whole name of the one you mean

Of the bolt it named both, then listed every other face of the bolt, 3,100 letters in all. Now it names the two, each with its size (316.6 and 376.9 mm2) and what it touches, and ends "write
the whole name of the one you mean". On the screen a click does this.

## A scan or a picture that is refused says what to do

![a scan that is not on its design](frames/scan-apart.png) ![a side photo with no squared paper](frames/side-no-lines.png)

Before: `scan: refused ManyFramesNoPose { frames: 3 }`. Now: "scan: the file has 3 pictures and nothing says where each was taken from; give --track, --poses or --turntable, or pick one with
--frame". So for each of the 145 lines in three lists: the scan's, the photo's and the scan tool's. All old and new sentences side by side: `../vugedge/sentences.md`, F to H.

## Still refused, in this order of use

1. The seat of a half-round key (SR1874).
2. A ball cut by a neck, as in a valve body (SR1819), and then finger scallops on a domed knob (SR1818).
3. A rounded root where a web meets a round eye (SR1873).
4. A rounding where a branch leaves a pipe (SR1817), or a neck wider than the ring it stands on (SR1875).
5. The bracket's 6 mm relief hole that just reaches the line where each bend begins (SR1820).
