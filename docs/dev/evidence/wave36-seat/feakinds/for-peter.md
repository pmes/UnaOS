# For Peter: the CAD app can now test a design for two more things

You asked for "the core of the CAD software to make models and don't forget to add materials analysis so that
designs can be tested in software". Until now a design could be tested for one thing: **stress** under a load. It can
now also be tested for:

1. **Natural frequencies.** Will it ring or shake apart? You get the lowest frequencies the part rings at, in Hz, and
   the shape of each.
2. **Buckling.** Will a slender part fold before it yields? You get how many times the loads it can take before it
   folds, and the shape it folds into.

Both use the part, supports and material you already set up for a stress study. In the study row you pick "natural
frequencies" or "buckling" and how many modes. The document stores this as `kind=modal modes=6` (or
`kind=buckling`); nothing else in it changes.

## The frames (docs/dev/evidence/wave36-seat/vugstudyface/frames/)

**16a, 16b, 16c: a cantilever's first three bending modes.** The bar is steel, 10 x 10 x 200 mm, held at one end.

- The `]` key steps from one mode to the next; `[` steps back.
- Each mode is drawn bent. The screen states the drawing size ("its largest motion shown as 20 mm") because a mode
  shape has no size of its own.
- The colours are the motion relative to its largest, not stress, and the legend says so.
- A square bar rings the same way up-down and side-to-side, so its modes come in pairs. The screen calls them a pair
  and says the drawn shape is one of them, not the only one.
- Measured against the textbook beam formula, the first pair is within 0.2 % and the second within 1 %. That 1 % is
  the shear correction a short, thick beam needs.

**17a: a column buckling.** The same bar, standing up with 1 kN pressing on its top.

- It buckles at 10.81 times the load. Euler's formula gives 10.79.
- It does **not** claim whether the column yields first. The highest stress is at the clamped edge, where stress does
  not settle as the mesh gets finer, so no number from there can be trusted. It says exactly that.

**17b: a stocky column that yields first.** This is half of a short column on rollers, so no edge is clamped. The
highest stress here is trustworthy, and the screen says: "yields first: at 23.50 times the loads the peak stress
reaches the design strength; it would buckle at 256.9 times".

**18: a part held by nothing.** It says "it can move 6 ways without bending", not six fake frequencies of 0.0001 Hz,
and then gives the frequencies the part shakes at by itself.

**19: a refusal.** A buckling study with no load says "a buckling study needs a load: its factor multiplies the
loads".

## How far each number can be trusted

The screen never says "accurate". Instead it says:

- **How much the number moved on a mesh twice as coarse**, for example "this frequency was 0.39 % higher". For small
  parts this check runs by itself; for bigger ones the `k` key runs it.
- **"this frequency can only come down as the mesh is refined"**, when that is a proven fact: the mesh has no curved
  elements, and the maths then guarantees it. Every frequency I measured did come down. Buckling factors can move
  either way, so they never get this sentence.
- **The solver's residual**, as a backward error, so you can see the eigen solve itself finished.

## What it does not do yet, said on the screen too

- **Frequencies:** undamped, linear, small motion. Not yet: damping, forced response (shaking it at a frequency),
  pre-stress, fatigue, heat, contact, plasticity.
- **Buckling:** a perfect part. Real parts with small flaws buckle lower: a column a little lower, a thin shell far
  lower.

## How it was checked

The checks are against textbook answers:

| Case | Textbook | Our answer | Where |
|---|---|---|---|
| Cantilever, first pair | beam formula | within 0.2 % | the product's own test |
| Free bar, stretching mode | textbook (Rayleigh-Love) | within 0.0003 % | the product's own test |
| Euler column, fixed-free | Euler's formula | within 0.15 % | the product's own test |
| Beam, simply supported | thick-beam theory (Timoshenko) | within 0.02 % | the prototype's measure |
| Plate | Leissa's tables | within 0.7 % | the prototype's measure |
| Euler column, pinned-pinned | Euler with shear | within 0.15 % | the prototype's measure |

The prototype is the same method in a test file, used to choose the design.

Each number was measured on several meshes.

- **Speed:** six modes of a 295,000-unknown part take about 4 minutes (238 s) and buckling about 1.7 minutes (104 s),
  using the fast solver from the last arc. A 17,000-unknown part takes 7 s and 3.5 s.
- **Units:** the material is read in the units its source publishes (7850 kg/m3 for steel), so a units mistake could
  not hide.
- **Densities:** every material in the library states a density with its source. If a material ever did not, the
  screen would say "the material ... states no density (absent, not invented): a natural frequency needs the mass".

- **A part that cannot buckle the way it is loaded** (a rod pulled between held ends; frames 20a and 20b) used to be
  refused as "did not settle". It is now checked directly: "it does not buckle under these loads: checked directly up
  to a million times them", or, where something at a held edge gets in the way, "it does not buckle below 351,700
  times these loads". The screen gives only the low figure, never a guess above it.
- **Faster and smaller** (later arc): six modes of the 295,000-unknown part now take 221 s and buckling 90 s, with
  127 MB less memory and exactly the same answers. The earlier "1.4x slower than the prototype" compared two different
  stopping rules.
- **A buckle near a held face is now always reported**, with a note to check it on a finer mesh. It used to be
  dismissed, and on a T-shaped part that was wrong.
