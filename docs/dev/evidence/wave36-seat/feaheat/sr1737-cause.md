# SR1737: why the friction prototype does not settle, and why its two starts end differently

Measured on the predecessor's prototype (feakinds/coulomb-prototype-B.diff.txt) with an instrument beside it (coulomb-instrument.diff.txt). Nothing is built.

## 1. The pin joint at 0.1: ONE corner's friction turns back and forth
Of the 34 pressed corners all but one have settled. Corner 137, at (-5.00, -0.04, 2.02), where the pin just begins to slide, slides 1.8e-4 to 2.4e-4 mm; its neighbours about 2e-3. Each pass its
friction keeps its size, 7.69 N, and turns by 80.9 degrees; the next pass turns it back (coulomb-pin-0.1-step-1.0.txt). 2 x 7.69 x sin(40.45) = 9.98 N, 7.5 % of the largest corner's 133 N: the
figure that was not explained.

THE CAUSE. The prototype takes the DIRECTION of a corner's friction from the pass before. A push of mu N that points against a slip d turns as d turns, so it resists turning like a spring of stiffness
mu N / |d|: the less a corner slides, the stiffer. Left on the right-hand side, that spring is answered one pass late. Where it is stiffer than the parts around it the late answer
overshoots, more each pass (1.8 times, passes 9 to 12), until the push only swings from side to side. No corner opens, closes, sticks or slips, so nothing the passes watch changes.

THE TEST OF IT. The same run taking half of each step: it settles in 23 passes, 76.8 s, all 34 sliding, 206.7 N of friction carried. (Between its neighbours, 104.8 at 0.05 and 577.5 at 0.3.)

## 2. Half steps are not the cure
The small pin at 0.3 settles, slowly, by 3 % a pass, with whole steps (6.7e-5 at pass 200) and three corners stuck. With half steps it never does: corner 2, one of those three, swings by 51 degrees
instead. It should stick, and the prototype lets a sliding corner stick only when its slip turns right round; one that turns sideways is never caught.

## 3. The two starts do end in the same state
| small pin at 0.1 | start sliding | start stuck | apart by | at corner 0 |
|---|---|---|---|---|
| moved, no play | 319.636 N | 324.714 | 5.078 | 5.078 N |
| loose | 102.093 | 109.500 | 7.407 | 7.407 |
| tight | 376.595 | 382.059 | 5.464 | 5.464 |
| pushed | 57.946 | 59.083 | 1.137 | 1.136 |
| loose and pushed | 45.193 | 45.193 | 0 | |
Every other corner is the same, in state, push and slip. Corner 0, at (10, 0, 0), does not slide at all: the study's own supports hold both parts there. How much of that hold is called friction
is not settled by the answer, and only the prototype's sum differed. So Coulomb's law was not shown to have two answers here, and neither start was wrong.

## What a scheme that settles would do (not built, not tried)
- Put the turning spring in the matrix: (mu N / |d|) (I - n n - t t) at each sliding corner, t its slip's direction. It is symmetric and never negative, so geom_core's roads take it. Only the size mu N then
  comes from the pass before, and that settles by itself in every run above.
- Try a corner that slides very little as a stuck one, and keep it so if the friction it asks for is under mu N, whichever way its slip has turned.
- Leave out of the friction a corner whose sliding the supports hold.
Still owed before any of it: a case with a closed form (none was checked), and loads put on in steps, for with friction the order matters.
