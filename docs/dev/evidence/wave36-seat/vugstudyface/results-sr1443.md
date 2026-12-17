# SR1443 — the study screen in the face core; setting a study up by hand

VUGSTUDYFACE, commit 1 of 5, branch exec-rmbp-vugstudy. The design and its MEASURE conditions are in design.md.

## What landed

`vugface_core::study`: the screen's state, rows, choosers, drafts, picks and statements, the job seam, the result
layers and the words. It is ONE module, because its parts share one state. Each later commit proves its part:
- SR1444: running;
- SR1445: the result;
- SR1446: the frames.

Hooks into the face's one order:
- view.rs `View::key`: after an open edit and the edge tool, before the photo's keys and the journal's.
- `motion`: the pointer's reading, one BVH hit per event while the screen is open.
- `release`: a pick step or a pinned reading, before the base pick.
- `overlay`: after the journal's panel, which is not drawn while the screen is open.

The other changes:
- raster.rs:
  - `light`, the shared light factor;
  - `fill_field` and `mix`, the per-vertex colour interpolated perspective-correctly;
  - the study's tints in `tri_colour`;
  - the glyphs `%`, `;`, `'` and `²` in the one font table, and `has_glyph`.
- help.rs: SHORTCUTS gains the `x` row, and `rows_for` / `pages_for` / `next_for` show the study's keys while the screen
  is open.
- Cargo.toml: fea_core, volmesh_core and material_core as in-tree path dependencies (the gap: MEASURE took the default).
  Cargo.lock gains their three edge lines; no new crate.

## Measured by tests/study_setup.rs (dev, by name: 5 passed in 0.06 s)

Every statement is made by keys and clicks alone on the lug's plate:
- `x`, then Enter: the material chooser first, because the body has none. Down, Down, Enter gives al-6061-t6.
- Then `material m1 of=lug lib=al-6061-t6` and `study t1 of=lug h=1 quarter=4`. h is the plate's smallest extent / 2,
  on a 1-2-5 step; quarter 4 because the plate has a curved face.
- The seven supports, each on a clicked face or a clicked (snapped) point, with flags toggled by Left / Right and
  vectors typed. The document then holds, verbatim:
  - `support support1 study=t1 kind=fixed face=[swept extrude s1l2]`
  - `support support3 study=t1 kind=cylinder face=[swept extrude h1] radial=yes axial=yes tangential=no`
  - `support support6 study=t1 kind=point at=[60 20 2] axes=[x z]`
  - `support support7 study=t1 kind=point-moved at=[60 0 0] axes=[x y z] by=[0 0 -0.01]`
  - and the other three.
- The six loads, likewise: `load load4 study=t1 face=[swept extrude s1l2] remote=[0 0 -50] at=[0 0 0]` (its point
  clicked), `load load6 study=t1 gravity=[0 0 -9810]` (no face), and the rest.
- The rows in words, with each unit:
  - `load load1: force [0 -100 0] N on [swept extrude s1l2] (plane, 40.00 mm²)`;
  - `material m1: al-6061-t6 (E 68.9 GPa, Poisson 0.33, yield 276 MPa, ultimate 310 MPa, recalled)`. The figures are in
    their published units; a first draft said "E 68.9 MPa", and that was fixed before this commit.

A row is edited and removed:
- Enter keeps the face; the value is retyped.
- `study t1 of=lug h=2.5 quarter=4` after an edit of h.
- Delete removes a row and `u` brings it back.
- A value that is not three numbers is refused: "bearing force: type three numbers (N), e.g. 0 -100 0".

The pointer names the face and its statement: `[swept extrude s1l2]: plane, 40.00 mm²; support root: fixed`.

The screen yields:
- An open sketch (`l`) and an open tree-row edit take `x`; an open screen over a sketch paints nothing.
- The help shows the study's 13 keys while the screen is open, and SHORTCUTS (with its `x` row) when it is closed.

## MEASURE C4: the open screen's keys against SHORTCUTS (asserted)

| key (screen open) | shadows a base key while open | its base meaning (back when the screen closes) |
|---|---|---|
| x | no (SHORTCUTS' own `x` row opens the screen) | |
| Up / Down | yes | the tree panel's rows (not drawn while the screen is open) |
| Left / Right | no | |
| Enter | yes | the tree panel's edit; a photo proposal's apply |
| Delete / BackSpace | yes | the tree panel's delete |
| r | yes | on a photo: crop |
| v | no | |
| k / Shift+k | no | |
| PageDown / PageUp | yes | a photo proposal card's pages |
| click | no (a pick step takes it; otherwise it pins a reading) | |
| pointer | no | |
| Esc | yes | back to select (no sketch is open while the screen takes keys) |
| Tab (in a list) | yes | a photo proposal's focus |

No key acts in a sketch or an open edit. The two vocabularies' disagreements with keyname_core are untouched: keys are
read by name through `FieldKey::of`, with no byte mapping and no modifier bit added.

## Go-reds (gored-*.txt), each run by name and reverted

- **yields-off** (the screen never yields): the yield test fails, because `x` opens the screen over the open sketch.
  - The first form of this test (an open row edit only) stayed GREEN: view.rs takes an open edit's keys before the
    screen.
  - The open-sketch case was added.
- **shadow-undeclared** (`r` dropped from `study::SHADOWS`): the key check fails ("r shadows a base key and is not
  declared").
