# Heat through a part, and a weight that stays while something shakes

## Heat

You can now say where heat goes into a part and where it leaves, and see how warm every place gets. If the part is held, you also see the stress that heat makes.

Three things can be said of a face: it is kept at a temperature, so many watts go into it, or it loses heat to air. They are at the end of the load list on the study screen.

Picture 01, `frames/01-heat-sink.png`: an aluminium heat sink with a 25 W chip under it. It settles 69.6 degrees warmer than the air, and the whole sink is within 3.5 degrees. So the metal is not what
limits it: more air or more fins would help, thicker metal would not.

Picture 02, `frames/02-hot-bore.png`: a steel block with something 80 degrees hotter in its bore than outside. Nothing pushes on it, and it is still stressed to 204 MPa, most of what that steel stands.

**What it does not say**
- How long the part takes to warm up: only where it settles.
- What a very hot face loses by glowing.
- That metal is weaker when hot: the factor of safety uses its strength at room temperature, and the screen says so.
- How much heat gets across two parts that only touch: it refuses, and asks you to glue them or take the heat out.

**Still owed**
- How well each metal conducts heat is from memory, for four metals. Someone has to read the figures against a printed handbook. Structural steel A36 has none, so it is refused.
- Every face that loses heat to air has to be picked by itself. The heat sink took 23. One line for "all the rest" should come next.

## A weight that stays while something shakes
Until now either every load on a part swung, or none did. Most real parts carry something all the time and are shaken as well. Now you can say which: on the study screen, put the
cursor on a load and press Left or Right, and it stands while the others swing. Heat always stands.

Picture 04, `frames/04-steady-beside-swinging.png`: a plate with a hole, pulled all the time with 6 kN and shaken across with 40 N. It lasts: its factor against repeated loading is 1.53. The lower figure is 1.35, against
bending for good, and it comes at the end of the shake where the small force points the other way from how you drew it. The old screen looked only at the way you drew it.

It is solved twice, so it takes about twice as long.

A support you move goes on swinging with the loads. A word to make it stand can be added.

## Parts that slide on each other
Still without friction. I now know why the trial of it would not settle: one spot that barely slides kept turning its friction from side to side. There is a way to cure that, not tried yet.
