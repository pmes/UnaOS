# What the study screen can now tell you (vugowed, SR1513-SR1519)

Three new answers for testing a part in software, and one refusal turned into an answer.

## The force on each support (press n on a stress result)

Each support now says how hard it holds the part, in newtons, and the twisting moment in newton-millimetres. Each
line names the point the moment is taken about. A pin or bolt hole also says how much force goes across the pin and how
much along it. That is what you size a fastener from.

- It never names a bolt size and never says a fastener is strong enough: no fastener strengths are known here.
- It never splits a face's total among the bolts on it.
- A last line checks that what it says adds up: the loads and the reactions it printed sum to a tiny number.
- When two supports touch, it says which one their shared corner is counted on.
- A frequency or buckling result has no reactions and prints none.

Pictures: frames/21a-lug-reactions.png and frames/21b-lug-reactions-640x480.png. The lug's fixed end carries the
2000 N pin load.

## Heating or cooling a part (a new load: temperature)

The seventh load kind is a temperature change in K, the same everywhere in the part. The part expands by its
material's own figure, and wherever it is held the holding force builds up stress.

- Checked against the textbook: a free bar grows exactly alpha x change x length with no stress. A bar held between
  two flat supports is squeezed at E x alpha x change (252 MPa for steel heated 100 K). Each support then carries
  25,200 N.
- The result says the strength it compares with is the room-temperature figure from the material's source. A hot
  part may be weaker, and that is not modelled.
- A material without an expansion figure is refused by name (stainless 304 today). So is a frequency or buckling
  study with a temperature.

Pictures: frames/23a-heated-bar.png (it says the steel passes yield at 252 MPa), 23b-heated-bar-reactions.png,
23c-buckling-with-a-temperature-refused.png.

## A pulled part no longer gets "no answer" at real sizes

A part in tension used to get "the search did not settle: no factor is given" once its mesh passed about 12,000
degrees of freedom. The check that answers "it does not buckle" now has its own limit. That limit was measured on this
machine: about a minute of checking at 37,000 degrees of freedom.

- It says its cost before it starts, and Esc stops it.
- The 23,000-degree rod now reads "it does not buckle below 151,500 times these loads".

Picture: frames/22-pulled-rod-check-cost.png.

## Not built yet, and why

- **Fatigue (a load that repeats).** No material in the library has a fatigue figure yet. Each figure needs a named
  source first.
- **The upper end of a "does not buckle below" answer.** It is a number hundreds of thousands of times the load, which
  you would not act on.
- **Choosing one of the two stress fields.** The screen already says how far apart they are.
