# Vug: warm parts, bolts of a class, and a bracket worked through from end to end

You can now give a part its metal from a longer list, warm it, tighten it, lift it for ever, and be told whether it holds, by the strength it has when it is that warm. While making sure of that I went looking for wrong answers and found
some. They come first. Pictures are in frames/, each with its words beside it in a .txt.

## First, what was wrong
1. **A joint that had come loose read as tight.** Two different metals held by a contact with no friction written on it "gripped whatever it takes". Warm them and they jam in the sum, where in life they slip:
   | the same bolted joint, a steel and an aluminium part | by hand | what Vug said |
   |---|---|---|
   | 20 degrees colder | 588 N | 663 N |
   | 60 degrees warmer | 2235 N | 2739 N |
   | warmed until the bolt has just come loose | **0 N** | **265 N** |

   Now it refuses, and asks for the friction between the two faces (picture 02).
2. **A rim that was lifting read as pressed.** On a tipped ring the true lift-off comes 4 to 12 % sooner than we said, and the hardest-pressed place read 2 to 4.5 % too low. Both are right now. On the parts we kept:
   | part | hardest pressed, then | now |
   |---|---|---|
   | the bracket under its bolt | 104 MPa | 135 |
   | the pin joint | 117 | 157 |
   | the press fit | 29.8 | 31.4 |
   | the press fit, twisted | 40.3 | 45.2 |
   | the shrink fit with friction | 51.6 | 66.0 |
   | the shaft with a shoulder | 224 | 224 |

   The five large moves are at a face's end against a square rim, where the true pressure has no bound. No mesh settles it, and the screen now says that the figure still moves. No safety factor, bolt pull or friction figure hung on it.
3. **Warm parts were judged as if they were cold.** The screen did say so. A steel part at 250 degrees has 71 % of the strength we used; aluminium at 200 has 79 % (picture 06).
4. **A bar free to grow was told to use a finer mesh.** It has no stress at all; that is what it says now (picture 01).
5. **A joint that stays put was refused as working loose** when the mesh was coarse. Now it says that this mesh cannot tell, and for how many rounds its figures hold (picture 03). At 400 N the bracket is still refused (04).
6. **A ring tipped off its rim** was refused for "asking 4128935 % more friction than it has". It now says that it is pulled off.
7. **Mine, caught before it reached you:** I had half-hard brass yielding at 310 MPa from memory. The standard's least is 170. And I first took steel to keep all its strength to 400 degrees: that is its strength once it has bent by 2 %. Where
   it starts to give is 42 %.

## 1. The metals (picture 05)
New: `bolt-8-8` and `bolt-10-9` for bolts of those classes, a strength for brass, and how much stainless grows. The same bracket, its bolt of soft steel and of class 8.8:
| safety of the thread | soft steel | 8.8 |
|---|---|---|
| when pulled hardest | 1.13 | 3.08 |
| lifted for ever | 1.56 | 3.32 |

Nearly three times as strong once, but only twice as good for ever: a hard bolt minds its thread more. When a factor leans on a typical figure and not on the least a metal may have, as with 6061 aluminium, the screen says that too.

## 2. Strength when warm (pictures 06, 07)
Each part is judged at its own warmest place, and the screen says how warm that is and how much strength is left. Hotter than the tables go, it gives no factor (07: aluminium at 333 degrees). It gives no life over 100 degrees, and it says
that it leaves out what cold does.

## 3. One bracket, from end to end (pictures 08 and 09; open parts/warm-bracket.vug, `x`, then `r`)
The bracket is aluminium now, held by one 6 mm steel bolt of class 8.8. We tighten the bolt to 4000 N, keep one end of the bracket 80 degrees warm and cool the other, then lift it by 3000 N, on and off, for ever.

Aluminium grows twice as much as steel. So **the warmth tightens the bolt**: 4000 N becomes 4864. With the lift it is 5148.
| the bolt's thread | class 8.8 | soft steel |
|---|---|---|
| safety when pulled hardest | 2.27 | **0.86: it gives** |
| lifted for ever | 2.39 | none is given: it gives the first time |

The same soft bolt was fine in the cold steel bracket (1.13). The warmth is what breaks it.

What I could check on paper: the heat (within 6 %), the 864 N (within 15 %, by treating the bolt's two ends as beams), the clamp left, the friction, the strength left, and every figure of the thread (to the last digit shown).
A finer mesh moves the thread's figures by under 2 %.

What nobody has checked, and you might lean on:
1. **The bracket itself gets no safety figure.** Its inside corners are drawn sharp. The screen says so. Nothing here tells you that the bracket holds.
2. How hard it is pressed at its hardest place, 144 MPa. It still climbs with a finer mesh.
3. That it stops creeping, after 72 lifts. That is the study's word; on paper I could only check it on plain parts.

**The friction, 0.2, is mine and made up.** So is how well heat crosses the joint. Put in your own.

## Two smaller things
- A block in a corner under a bolt, left over from last time, can be drawn and holds to its sum: 603 N along the edge, held at 99 % of it and refused at 101 %.
- A long list of metals ran off a small screen. It scrolls now.

## Three older pictures that changed (frames/remade/)
| before | after | what you see |
|---|---|---|
| 02-material-chooser-before.png | 02-material-chooser-after.png | the metal list: brass has a strength, and the two bolt steels are in it |
| 23a-heated-bar-before.png | 23a-heated-bar-after.png | the bar at 120 degrees is told what is left of its strength; seven more lines, so the bar is drawn a fifth shorter |
| 23b-heated-bar-reactions-before.png | 23b-heated-bar-reactions-after.png | the same figures. Before, "peak: not a reliable number" was printed on top of the first reaction and you could read neither |

That last one is clear now only by luck: a few more lines of reactions would put the two on top of each other again. It is written down as an open fault, not mended.

## Every figure from memory or from a web page
"Web, standard": the standard's own text was read on a public page. "Web, quoted": a page that quotes it. "Memory": nobody has looked; please read it against a book. The screen says "recalled" for all of them.
| figure | from | read |
|---|---|---|
| bolts 8.8: 640 / 800 MPa, over 16 mm 660 / 830; 10.9: 940 / 1040 | ISO 898-1, the least allowed | web, quoted |
| brass C36000: 170 / 380 MPa, half-hard rod to 25 mm | ASTM B16, the least allowed | web, quoted |
| brass grows 0.0000205 a degree, stainless 304 0.0000172 | makers' and ASM data | web, quoted |
| steel: stiffness, growth 0.000012, weight | EN 1993-1-1 | web, standard |
| soft steel's strength left at 200, 300, 400 degrees: 0.807, 0.613, 0.420 | EN 1993-1-2, where it stops being elastic | web, standard |
| the same whole to 100, 0.36 at 500, 0.18 at 600 | the same table | memory |
| bolts' strength left, 100 to 600: 0.968, 0.935, 0.903, 0.775, 0.55, 0.22 | EN 1993-1-2, Annex D | web, standard |
| stainless's, 100 to 500: 0.82, 0.68, 0.64, 0.60, 0.54 | EN 1993-1-2, Annex C | web, standard |
| 6061's, 100 to 300: 0.95, 0.79, 0.31, for up to 2 hours | EN 1999-1-2 | web, standard |
| stiffness left when warm: steel at 200, 300, 400: 0.9, 0.8, 0.7 | EN 1993-1-2 | web, standard |
| the rest of the steel's, all of stainless's and of 6061's | the same standards | memory |
| what a steel bears swinging: half of what it breaks at, for polished bars | Shigley, a rule of thumb | memory |
| a rolled thread weakens a bolt 2.2 or 3.0 times, a cut one 2.8 or 3.8 | Shigley | web, quoted |
| under the head 2.1 or 2.3, and where strong bolts begin (600 MPa) | Shigley | memory |
| whole rolled bolts 129 and 162 MPa, used only to compare | Shigley | memory |
| how the bolts' steel carries and stores heat | EN 1993-1-2 | memory |

## Where to be careful
- Hot metal creeps: slowly gives under a load that stands. That is not in it. Nor is a weld.
- Aluminium's figures are for up to two hours at that heat. After longer it is weaker, and it does not all come back.
- Aluminium 6061's strength here is a usual one, not the least you may be sold. The screen says so.
- The nut is one piece with the bolt; the spanner's twist and what settles afterwards are left out. Both take some of the pull away.
- A ring tipped until half of it is off its seat, on a fine mesh, was refused after a quarter of an hour as not settling. Safe, and slow.
- In a corner, "pressed with" reads 5 to 8 % high, for each face holds the other. How much friction holds is right all the same.
- Nothing here has been checked against a measured part.
