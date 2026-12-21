# VUGVOLGENERAL (LEDGER SR1341) — results

Branch `exec-rmbp-vugvolgeneral`, cut `629f6cd40`. Three commits: 1 `2d540b6aa` (geom_core `insphere`, volmesh_core
`del3`), 2 `e8aac738d` (surface + general road + volmesh_core tests), 3 (fea_core proofs + docs + this evidence).
Host Rust only. Every suite at the default thread count. Every number below is printed by a test in this tree; the
log it came from is named.

## The API added

```rust
// geom_core (commit 1, granted)
pub fn insphere(a: Vec3, b: Vec3, c: Vec3, d: Vec3, e: Vec3) -> Predicate;

// volmesh_core
pub fn mesh_general(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<GeneralMesh, Refusal>;
pub fn mesh_general_rounds(body: &Brep, params: &MeshParams, field: &SizeField, max_rounds: u32, tol: Tol) -> Result<GeneralMesh, Refusal>;
pub fn general_estimate(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<u64, Refusal>;
pub fn mesh_body(body: &Brep, sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<BodyMesh, Refusal>;            // was the swept mesh or NotSwept
pub fn mesh_body_sized(body: &Brep, sweep: &Sweep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<BodyMesh, Refusal>;
pub enum BodyMesh { Swept(SweptMesh), General(GeneralMesh) }      // .mesh() -> &VolMesh, Display
pub struct GeneralMesh { pub mesh: VolMesh, pub stats: GeneralStats, pub log: Vec<(&'static str, u32, f64)> }
pub struct GeneralStats { nodes, corners, elements, boundary, min_angle_2d_deg, min_dihedral_deg, max_dihedral_deg,
    volume, volume_linear, body_volume, rounds, reconcile, surface_nodes, interior_points, quality_inserted,
    relocated, peeled, untangled, bad_before, bad_after, estimate }                                  // Display
pub enum Entity { .., Edge { id: Id } }
pub const MIN_EDGE_DIHEDRAL_DEG: f64 = 90.0;  pub const MAX_ROUNDS: u32 = 32;  pub const MAX_RECONCILE: u32 = 16;
pub const RADIUS_EDGE: f64 = 2.0;  pub const QUALITY_DIHEDRAL_DEG: f64 = 10.0;  pub const MIN_GENERAL_DIHEDRAL_DEG: f64 = 5.0;
pub use brep_core;  pub use brep_core::SurfaceKind;
```

Condition 3: `mesh_body` / `mesh_body_sized` changed return type. The content search (api-callers.txt) finds them
called only in volmesh_core's own src and tests; no other crate calls them, so no caller stops compiling. The swept
bit-identity test (`uniform_identity`) is untouched and green.

## Refusals (new, each with a Display, each reached by a test)

| refusal | reached by | printed |
|---|---|---|
| `EmptyBody` | general_refuse | the body holds no solid |
| `MultipleSolids{solids}` | general_refuse (two boxes apart) | the body is 2 separate solids; a mesh for analysis is one solid |
| `UnsupportedSurface{face,kind}` | general_refuse (chamfered boss rim), general.rs (cone frustum, hemisphere) | face Id(39) is a Cone; the general mesher takes planes and cylinders |
| `UnsupportedCurve{edge}` | not reached by a test: a guard (no plane / cylinder body brep_core builds at this base has an edge that is neither a line nor a circle) | edge Id(..) is neither a line nor a circle |
| `SharpEdge{edge,degrees}` | general_refuse (oblique extrude) | the faces at edge Id(12) meet at 73.30 degrees, under 90 |
| `SharpFaceCorner{face,vertex,degrees}` | general_refuse (50 degree prism) | face Id(16) has a 50.00 degree corner at vertex Id(1), under 60 |
| `NotConforming{rounds,at}` | general_refuse (thin wall, 1 round); general.rs go-red (untangling off, 3 rounds) | the mesh did not conform to the body within 1 rounds; last at (0.833, 0.833, 0.000) |
| `TooLarge` (existing) | general_budget: estimate refusal, and in-meshing at a mid budget | the mesh needs 17127 elements, the budget is 11084 |
| `Aspect` (existing) | the floor: an element under 5 degrees after the sliver step restarts the round; at MAX_ROUNDS refused | — |
| `ElementInverted` (existing) | an inverted curved element at MAX_ROUNDS | — |
| `MeshTooCoarse{Entity::Edge}` (existing, new entity) | general_refuse | Edge Id(10) at h 5 spans more than 45 degrees per element edge; h 3.926991 passes |

## The fixtures (tests/general.rs, volmesh-suite.txt)

h 5, 4 per quarter turn on curved fixtures. Every fixture: conforming, every det J positive at corners and the 4- and
11-point rules, one Name per boundary triangle (from the face mesh it came from), nodes of curved faces on their
surface to 1e-9, every brep vertex a node, every brep edge a chain of mesh edges, per-face areas against brep_core.

| fixture | nodes | T10 | dihedral min .. max | worst det J / 6V | flat area rel | curved area rel | volume rel | rounds (why) | quality ins / relocated / bad before -> after | ms |
|---|---|---|---|---|---|---|---|---|---|---|
| (a) bar 10x10x100 | 4428 | 2697 | 10.19 .. 163.42 | 1.0000 | 6.8e-16 | 0 | 5.1e-15 | 1 | 24 / 1 / 30 -> 0 | 1921 |
| (b) plate 40x30x10 minus r5 | 24142 | 17127 | 10.01 .. 164.71 | 0.0054 | 1.0e-6 | 5.9e-6 | 8.4e-7 | 2 (tiling) | 148 / 26 / 174 -> 22 | 5457 |
| (b) Kirsch quarter t5 | 4849 | 2440 | 10.94 .. 165.63 | 0.8235 | 1.2e-7 | 4.0e-6 | 5.0e-8 | 5 (protection x4) | 39 / 12 / 33 -> 17 | 4733 |
| (c) L bracket | 8933 | 5978 | 10.01 .. 165.61 | 1.0000 | 1.7e-15 | 0 | 1.3e-15 | 2 (protection wall) | 60 / 25 / 70 -> 18 | 2547 |
| (d) boss r5 | 23809 | 16935 | 10.02 .. 166.91 | 0.7323 | 6.0e-6 | 6.3e-6 | 7.8e-7 | 1 | 133 / 32 / 180 -> 34 | 4360 |
| (e) fillet r3 | 16778 | 11755 | 10.01 .. 162.84 | 0.8524 | 1.2e-7 | 6.5e-6 | 7.7e-8 | 1 | 84 / 11 / 83 -> 16 | 2377 |
| (f) round pocket r5 | 25842 | 18477 | 10.01 .. 165.65 | 0.3519 | 3.1e-6 | 5.3e-6 | 4.4e-7 | 2 (tiling) | 201 / 118 / 248 -> 95 | 9508 |
| (f) square pocket | 3018 | 1705 | 10.92 .. 160.69 | 1.0000 | 5.7e-16 | 0 | 5.0e-16 | 1 | 25 / 0 / 24 -> 0 | 1424 |
| (h) thin 20x10x1 at h5 | 2354 | 1133 | 10.93 .. 162.62 | 1.0000 | 5.7e-16 | 0 | 1.4e-16 | 6 (protection x5) | 11 / 1 / 13 -> 0 | 2053 |
| bar minus r2 hole (untangling test, 3 rounds max; untangle-test.txt) | 133582 | 97257 | 5.00 .. 171.41 | 0.0048 | 8.6e-7 | 6.3e-6 | 1.8e-6 | 1 | 494 / 150 / 7 untangling moves | 22 s |

Condition 1 (slivers): "bad before -> after" is the count under the quality targets (radius-edge 2, dihedral 10)
before the quality pass and after the sliver step; what remains is between 5 and 10 degrees. No fixture returns an
element under 5 degrees. The sliver step that is in this arc: relocation of interior vertices (Freitag &
Ollivier-Gooch), peeling of cylinder chord slivers, untangling of curved elements the sagitta inverts, and a restart
refined at any element still under the floor.

Measured band over the nine fixtures: dihedral 10.005 .. 166.912; flat area worst 6.0e-6; curved area worst 6.5e-6;
curved volume worst 8.4e-7. Pinned: dihedral within (9, 176), curved area < 1e-5, curved volume < 2e-6, flat area <
3e-5. Hole walls |r - 5| 2.7e-15, |r - 10| 1.8e-15. Deterministic: plate digest 0xd3267ebde7bd700e twice, bracket
0x61706db614098a43 twice. Convergence (plate quarter, n 2 -> 4 -> 8): observed rate 3.718 / 3.901 (theory 4), pinned
>= 3 on n 4 -> 8.

## Both roads on the swept fixtures (tests/general.rs)

| fixture | h | swept T10 | general T10 | swept volume rel | general volume rel | swept dihedral | general dihedral |
|---|---|---|---|---|---|---|---|
| bar x100 | 5 | 960 | 2697 | 9.1e-16 | 5.3e-15 | 26.57 .. 129.23 | 10.19 .. 163.42 |
| quarter plate x2 | 5 | 4935 | 15491 | 3.9e-7 | 6.3e-8 | 17.78 .. 130.92 | 10.03 .. 168.96 |
| annulus x10 | 5 | 930 | 5682 | 2.7e-5 | 5.2e-6 | 16.23 .. 146.57 | 10.02 .. 167.68 |
| wall revolved | 5 | 2886 | 2625 | 7.1e-6 | 7.8e-6 | 19.14 .. 140.62 | 10.07 .. 163.59 |
| shaft revolved | 4.5 | 3094 | 14721 | 8.4e-5 | 6.0e-5 | 15.07 .. 146.90 | 7.38 .. 167.60 |

## Accuracy beside the swept road (condition 2; fea_core tests, fea-general.txt)

Cantilever 10 x 10 x 100, Timoshenko tip 0.20156 mm, mid-span sigma_zz 30 MPa (SR1333 bands: tip 1 %, mid-span 2 %):

| mesh | DOF | bytes | tip / Timoshenko - 1 | mid-span / 30 - 1 | ZZ relative eta | worst dihedral | ms |
|---|---|---|---|---|---|---|---|
| swept h 5 | 5043 | 69,442,784 | -1.0813 % | +0.2248 % | 0.0505 | 26.57 | 5732 |
| general h 5 | 13284 | 195,034,208 | -0.8560 % | +0.1297 % | 0.0319 | 10.19 | 20199 |
| swept h 3.333 | 17568 | 240,884,384 | -0.8821 % | +0.1132 % | 0.0288 | 23.47 | 34097 |
| general h 3.333 | 24600 | 350,198,432 | -0.7586 % | +0.1302 % | 0.0238 | 10.00 | 46086 |

Finest: swept MET / MET, general MET / MET. Pinned (general): (-0.008560, 0.001297), (-0.007586, 0.001302) +/- 5e-4.

Kirsch quarter plate, hole r 10 in a 200 x 200 plate, SIGMA 100, thickness 5 on BOTH roads (departure: the plan's
2 mm is 15,005 general T10, about 85k DOF, 18 rounds and 54 s of meshing alone, past the 120 s test limit), Heywood
gross 3.0322, SR1336's band 3 %:

| mesh | DOF | bytes | Kt | Kt / Heywood - 1 | ZZ relative eta | worst dihedral | ms |
|---|---|---|---|---|---|---|---|
| swept n 4 | 8361 | 94,279,136 | 2.9281 | -3.434 % MISS | 0.0072 | 17.60 | 4154 |
| general n 4 | 14553 | 176,827,424 | 3.0741 | +1.381 % MET | 0.0073 | 10.08 | 11226 |
| swept n 8 | 10197 | 115,132,640 | 3.1009 | +2.264 % MET | 0.0035 | 9.96 | 5383 |
| general n 8 | 22470 | 305,134,112 | 3.0874 | +1.821 % MET | 0.0023 | 10.01 | 17308 |

Pinned (general): Kt 3.0741, 3.0874 +/- 1e-3. DOF ratio general / swept 1.74 and 2.20; bytes 1.88 and 2.65.

L bracket (union of two boxes overlapping in volume; general road only), h 4: 8076 T10, 36,516 DOF, 583.8 MB, 41.9 s;
reactions balance (force 5.56e-11, moment 2.08e-11); worst von Mises 213.71 MPa at (10.00, 10.94, 2.00), 0.94 mm
from the re-entrant edge, `on_support` false; ZZ relative eta 0.0895, largest eta_e 0.201 at centroid (8.58, 10.43,
17.37), 1.48 mm from the re-entrant edge; coarse flags 0.

A brep_core fact the fea tests met: a face's Name is its place in its own operation (`Extrude Side(loop, edge)`,
`CapStart`, ...) and a boolean keeps the operands' Names, so two boxes extruded from one rectangle give two faces
each Name (the bracket: A's x = 40 end and B's x = 10 side are both `Extrude Side(0, 1)`; the Kirsch body: three
faces `Extrude Side(0, 0)`). volmesh_core names each boundary triangle by its face mesh (and carries the face Id),
which is exact; a study selecting by Name cannot single such a face out. The fea tests tag each operand's face Names
(`a += 100 k`) before the boolean. Owed to the naming lane (RD-2, names carry their source).

## Cost per fixture (tests/general_cost.rs, one test, counting allocator)

| fixture | T10 | ms | peak bytes |
|---|---|---|---|
| (a) bar | 2697 | 1803 | 4,364,496 |
| (b) plate minus r5 | 17127 | 4823 | 7,306,135 |
| (b) Kirsch quarter t5 | 2440 | 3171 | 2,105,703 |
| (c) L bracket | 5978 | 2123 | 2,890,671 |
| (d) boss | 16935 | 3045 | 7,157,259 |
| (e) fillet | 11755 | 2326 | 5,268,490 |
| (f) round pocket | 18477 | 5208 | 7,538,961 |
| (f) square pocket | 1705 | 797 | 1,132,901 |
| (h) thin wall | 1133 | 1802 | 977,039 |

## Termination (condition 4)

- Element budget, before allocation (general_budget): estimate 1,527,350,648 against budget 100,000 refuses TooLarge
  with a peak of 11,852 bytes (< 4,000,000).
- The estimate is a field figure, not an upper bound: 5042 against the real 17127 (ratio 0.294) on the plate,
  because protection and the curvature rule refine past it. A budget between the two (11084) refuses TooLarge from
  inside the meshing by name.
- MAX_ROUNDS: `mesh_general_rounds(thin, 1)` refuses NotConforming after 1 round (8 rounds mesh); the untangling
  go-red reaches NotConforming at 3 rounds; a restart with no source refuses NotConforming instead of repeating.
- No test past 120 s: the longest is the fea cantilever at 87 s and 106 s (fea-general.txt, machine load about 5).

## Go-red, one per table (gored/*.txt and gored/summary.txt; each file restored byte-identical by sha256; the floor row appears twice in the summary: its first run found a panic on a restart with no source, fixed before commit 2, and the rerun refuses NotConforming)

| table | mutation | result |
|---|---|---|
| insphere | a sign in the stage-A determinant | RED: cospherical points not Zero |
| del3 | insphere's orientation swapped in the cavity test | RED: Undecidable |
| general fixtures | no mid node on a curved face | RED: Untagged (plate) |
| untangling | `untangle` returns at once | RED: NotConforming within 3 rounds |
| the 5 degree floor | floor + 2 degrees | RED: NotConforming |
| general_refuse | MIN_EDGE_DIHEDRAL_DEG 90 -> 60 | RED: the oblique extrude meshes |
| general_budget | the in-meshing TooLarge budget + 1 | RED: budget mismatch |
| general_cost | the 120 s limit -> 1 ms | RED |
| refuse.rs road | the swept road never chosen | RED: the plain bar not Swept |
| no_std | a `std::` path in general.rs | RED: E0433 under --no-default-features |
| fea Kirsch | no mid node on a curved face | RED: Untagged |
| fea cantilever | load x 1.01 | RED: outside the pin |
| fea bracket | Fixed -> Roller | RED: free modes |

`cargo check -p volmesh_core --no-default-features` rc 0; `cargo check -p geom_core --no-default-features` rc 0.

## The cutter seam (condition 6)

At this base the Kirsch quarter by `difference` then `intersection` refuses `Contact "vertex on face"` (the cutter's
seam vertex lies on the clip plane y = 0), and the corner-cylinder variant refuses `"edge meets edge"`
(probe-fixtures.txt). With the cutter's seam rotated to 45 degrees the body validates (V = 2(1e4 - 25 pi) exact).
When SR1337 (flush booleans) removes that refusal, the Kirsch fixture should drop its 45 degree seam: the seam splits
the hole wall into two cylinder faces, a chain the mesher must keep but the physics does not need.
