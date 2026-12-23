# Vug: friction between parts, and heat that takes time

Three things a study could not answer before. Every picture is in frames/, with its words beside it in a .txt; the parts are in parts/ and open in Vug (`x`, then `r` to run).

## 1. Will a pressed joint hold? (frames 01 and 02)
Write `mu=0.15` on a contact and the two parts hold each other by friction instead of not at all.
- **01**: an aluminium hub shrunk 0.02 mm onto a 16 mm steel shaft, 15 N m on the shaft. It holds, with 33.8 % in hand: it would let go if the friction were 0.099 instead of 0.15. The screen also says how
  much of the joint creeps (the ends move about 0.002 mm) and where most.
- **02**: the same with 25 N m. The study is refused, and says the whole face slides and what to change.

Checked against the sums a book gives: a block on a slope lets go within 0.1 % of the right angle, and a shrunk hub within 1 % of the right torque and pull.

Where to be careful: the loads go on once and all together. A joint that is loaded, let off and loaded again may sit differently, and the screen says so. Friction where an edge or a shoulder presses is not
done; it is refused.

## 2. Heat through a joint, and heat "on the rest" (frame 03)
- `face=rest` puts the air on every face you did not name. The heat sink that took 24 lines takes 4 and gives the same answer to the last digit.
- `conductance=` on a contact says how well the joint passes heat.
- `swing=no` on a moved support says it stays put while the load comes and goes, so fatigue does not count it.

**03**: 25 W into a brass plate, an aluminium sink against it. The plate settles 96 K up, and the joint itself costs 5 K of that.

Where to be careful: the joint passes heat over the whole face, even where it has opened. The screen says that.

## 3. How long does it take, and what is the worst moment? (frames 04, 05, 06)
`time=8` on the study says how things stand after 8 seconds; `reach=40` asks how long until every place is 40 K warmer.
- **04**: the same heat sink. 126 seconds until all of it is past 40 K.
- **05**: a steel brake disc, 12 kW for 8 seconds, its bore kept cool. The faces reach 63 K up, which a sum on paper gives too. The stress at the bore is 165 MPa and still rising, 1.4 below yield.
- **06**: a steel ring dropped in water 150 K colder. The worst stress, 97 MPa, comes about 1.2 seconds in; after a minute it is nearly nothing. A study of the settled heat would have said there was no
  stress at all.

Where to be careful: all heat starts at once and stays as it is, so a brake let go again is not covered. Glowing is not counted. The strength used is the one at room temperature. A shock shorter than the
mesh can see reads low: in one check, 19 % low at the very first instant and about 1 % low at the worst moment.

## Still owed
- Figures for how much heat a metal takes up are from memory for four metals (S235, 6061-T6, 304, C360) and need checking against a printed table. A36 and the plastics have none, so a timed study on them is
  refused.
- `time=` and `reach=` are typed in the document; there is no key for them yet.
- Friction at edges and shoulders; loads put on in an order; heat that is switched on and off; a joint that passes more heat the harder it is pressed.
