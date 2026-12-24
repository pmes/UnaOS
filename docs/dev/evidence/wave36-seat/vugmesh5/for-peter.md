# What changed for a person studying a part (vugmesh5, wave 36)

**Seven of the ten everyday parts can be studied now. It was two.** The bearing housing, the bracket, the pulley, the bolt, the mitred pipe elbow, the
hinge leaf and the screwdriver handle all give an answer. Three do not yet: the knob, the snap clip and the gearbox cover, and so does the elbow when its
bend is round. The screen says for each what stops it. The table is in sr1716.md.

**The countersink over an edge works.** A normal 90 degree countersink that runs over the edge of a plate used to be refused, because it leaves a sharp
edge of 45 degrees. So was a hole wider than half its shaft. Both are studied now. Pictures: ../vugmesh/frames/16-countersink-knife-edge-studied.png and
12-wide-cross-hole-studied.png. The line is at 40 degrees; sharper than that is refused at once, with the angle: 18-cross-hole-too-wide-refused.png.

**The screen warns about a thin edge.** We checked that the stress on such an edge is a real figure: on three parts, made finer and finer, it moved by less
than 2 %. But a real part chips there. So when the highest stress is on one, the screen says it holds and tells you to round or chamfer the edge.

**Rounded blocks work.** A block whose top edges are all rounded is studied; before, it was refused where the roundings meet at the corners. Picture:
frames/01-block-top-studied.png.

**A warning is gone from the bolt.** It used to say that one piece of its mesh was badly shaped and the stress there not reliable. The mesher makes
room for such pieces now. The bolt's figure is the same as before, 32.69 MPa. In 632 test parts not one bad piece is left.

**Parts that settle, whatever their size.** Before, a tapered plug or a wide hole could be refused at one mesh size and fine at the next. We
tried 288 simple parts with sharp edges: 58 used to be refused, none is now. The same for 720 with sharper edges still.

**Two parts that touch:** three faults are gone. Two rings fitted into each other were refused when the outer was exactly twice the inner's width; two parts
that share a sloping face could keep the machine busy for ever; two parts that close a hollow between them were refused.

**A pipe tee works,** with the branch as wide as the pipe, and so does a shaft with a slanted oil hole.

**What to know.** The bearing housing takes about a minute and a half, and it is near the limit of what the mesher will try: changing it a little might
make it give up. A few pointed cones still have one flat piece near the tip; it is within what we allow, but not as good as the rest.
