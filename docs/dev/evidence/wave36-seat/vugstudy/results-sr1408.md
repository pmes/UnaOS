# SR1408 FEAROUNDHOLE: the general road's octree splits on the field at a leaf's centre; the mesher can be stopped

Branch exec-rmbp-vugstudy, commit 2 of 4. volmesh_core only (src/general.rs, src/lib.rs; tests/octree.rs and
tests/mesh_stop.rs new).

## The rule

SR1341's octree split a leaf while its side exceeded the size field's Lipschitz lower bound over the leaf,
h(c) − (grade − 1)·0.866·side. Near a small hole that put interior points at 0.35 to 0.69 of the field's own size; the
design's tables (design-round.md §1) measured it. The default is now `Octree::Centre`: split while the side exceeds the
field at the leaf's centre. `Octree::LowerBound` stays reachable through `GeneralOptions` for the proof's comparison
with the finer mesh; no default road takes it. A uniform field meshes identically under both rules (the bound is
clamped to h).

## Measured and pinned (tests/octree.rs)

| body | rule | tets |
|---|---|---|
| round-hole cantilever, h 5, 4 per quarter turn, grade 1.3 | centre | 20,851 (PIN_CENTRE) |
| same | lower bound | 27,312 (PIN_LOWER) |
| plain bar, uniform field | both | 2,697, node for node |

The default road (`mesh_general`) equals the centre rule node for node.

## Pins: none moved

The whole volmesh_core suite passes on the new default: 19 binaries, 58 passed. So do fea_core's general-road
binaries: general_kirsch, general_bracket, general_cantilever and durable_names, 7 passed (sr1408-*.txt). The design
measured the same with the reverted patch: the 20 graded general-road tests passed.

## The stop (tests/mesh_stop.rs, one test with a counting allocator)

A full round reports its steps: "starting a round", "the surface", "inserting points", "quality", "quadratic nodes".
A stop at the third "inserting points" check returns `Refusal::Stopped { round: 1 }` 0.0019 s after the stop (dev).
The watch is never asked again and the heap is back to its pre-call level, +0 bytes.

## Go-reds (applied, run, reverted)

- The centre rule replaced by the lower bound: octree.rs fails, (27312, 27312).
- The interior-insertion check disabled: mesh_stop.rs fails (the stop is never reached).

## VOLMESH-TIE, owed

The non-multiple jump's cause: tiling restarts (design-round.md §1). A 10 x 15 box at h 10/3 meshes to 33,976 tets in
5 rounds; under the centre rule, 9,401.
