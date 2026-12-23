# Heat through a part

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
