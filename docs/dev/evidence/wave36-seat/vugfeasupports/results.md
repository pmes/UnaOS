# VUGFEASUPPORTS (SR1349): measured results

Branch exec-rmbp-vugfeasupports, cut b22ded29f. Every figure below is printed by the test named and pinned there; the
logs are after-cargo-test-*.txt beside this file. Target and measured side by side; a MISS is written as a MISS.

## 0. Baseline at the cut

`cargo test --offline --locked --no-fail-fast -p fea_core -p geom_core -p material_core -p volmesh_core -p brep_core
-p sketch_core -p mesh_core`, rc 0: 84 binaries, 271 passed / 0 failed / 0 ignored (brep 55, fea 66, geom 44, material 19,
mesh 30, sketch 20, volmesh 37) (baseline-cargo-test.txt).

## 1. Part 1: supports (pins, roller on a cylinder, prescribed displacement)

fea_core on the part-1 tree: 43 binaries, 74 passed / 0 failed (66 baseline names, none missing, 8 added)
(after-cargo-test-fea_core-part1.txt).

### 1.1 The cylinder fit (tests/cylinder_fit.rs)

| face | radius | axis | deviation (mm) |
|---|---|---|---|
| round bar side r 5 (340 triangles) | 5.000000000000000 | z | 8.88e-16 |
| full annulus bore r 10 | 10.000000000000000 | z | 1.78e-15 |
| full annulus outside r 20 | 20.000000000000000 | z | 3.55e-15 |
| plate hole 1 (15, 15) | 5.000000000000000 | z | 1.78e-15 |
| plate hole 2 (45, 15) | 5.000000000000001 | z | 3.55e-15 |
| quarter annulus bore | 10.000000000000000 | z | 0 |
| revolved inner cylinder | 5.000000000000000 | y | 8.88e-16 |
| coarsest hole the mesher makes (r 8, far field 6.28: 60 nodes, 20 triangles) | 8.000000000000000 | z | 3.55e-15 |

Largest deviation / radius 7.11e-16 (pinned 1e-13). Refused: a plane (the plate's cap and the quarter annulus's y = 0
face, deviation infinity), the revolved cone (1.0000000000000018 mm), the bore and the y = 0 plane under one Name (a face
cylindrical over part of its nodes only: 2.13 mm), the bar's side with every node moved radially by +/- 2 Tol.lin
(2.0226e-6 mm).

### 1.2 (a) The bore held by a pin, outside pressure 100 MPa (tests/lame_bore.rs)

Reference: Lamé with u(r_i) = 0, σ_r(r_o) = −p (Timoshenko & Goodier §28, §33): hoop −40.6780 / −76.2712 MPa, σ_r
−135.5932 / −100 MPa, u_r(r_o) −4.627119e-3 mm.

| model | level | hoop r_i | hoop r_o | σ_r r_i | σ_r r_o | u_r r_o | max abs u_r(r_i) mm | rim flagged |
|---|---|---|---|---|---|---|---|---|
| full annulus, `Cylinder { radial }` | h 5, 4 / quarter turn | +0.2738 % | +0.1084 % | −0.9106 % | −0.1417 % | +0.0043 % | 5.4e-21 | no |
| full annulus | h 2.5, 8 | +0.1830 % | +0.0198 % | −0.2681 % | −0.0231 % | −0.0001 % | 1.4e-21 | no |
| quarter, `Roller` on the bore | h 5 | +1.0167 % | +0.1024 % | −0.4139 % | −0.1154 % | +0.0038 % | 8.1e-21 | no |
| quarter | h 2.5 | +0.3637 % | +0.0157 % | −0.2387 % | −0.0180 % | +0.0005 % | 2.2e-21 | no |

Target 1 % at the finer level: MET on every quantity of both models. Roads 1.01e-9 (full h 5) and 4.31e-10 (quarter h 5),
pinned 2e-9. The bore's rim (a frictionless pin meeting the end faces at 90 degrees) is not flagged, and its hoop stress
converges under refinement (+0.27 % to +0.18 %, +1.02 % to +0.36 %): not singular-suspect, as the roller rule says.

### 1.3 (c) Prescribed displacement and superposition (tests/prescribed.rs)

- Bar 10 x 10 x 100, nu 0, root Fixed, tip `Moved (0, 0, 0.1)`, no load: σ_zz = E δ / L = 200 MPa, max |σ_zz / 200 − 1|
  2.96e-13, other stresses below 1.84e-11 MPa; reactions −19,999.9999999997 / +20,000.000000001 N (closed ±20,000); energy
  1000.000000000 N mm (closed 1000), all of it the reactions' work (2000 = 2 U), identity 4.27e-14; roads 2.20e-10. MET.
- Guided cantilever (tip `Moved (0, −0.1, 0)`; a moved face cannot rotate, the closed form P = δ / (L³ / (12 E I) +
  L / (k G A)) = 193.948798 N, Timoshenko k 5/6): reaction 198.144288 N (+2.163 %) at h 5, 197.370558 N (+1.764 %) at
  h 10/3. SR1333's band for the same meshes (the free tip): −1.081 / −0.882 %. **MISS against that band** by about a factor
  two: the moved face is a second clamp, both ends now restrain the section's contraction and rotation. Converging.
- Superposition (A' force on the top face, tip held at zero by the same `Moved`; B tip moved, no load; C both):
  max |u_C − (u_A' + u_B)| / max |u_C| 4.79e-15, reactions 4.12e-13, U_C − U_A' − U_B 1.21e-12, Betti f · u_B = −R_A',tip
  · δ to 1.56e-15 (24.998253 both). Pinned 1e-11.

### 1.4 (f) Two pins, (g) their free modes, and the rotated plate (tests/two_pins.rs, tests/pin_modes.rs)

- Statics (P 1000 N on x = 80, pins at x = 15 radial + axial and x = 45 radial): R1y −1166.6666666671 (closed −1166.6667),
  R2y 2166.6666666672 (closed 2166.6667), R1x + R2x −1.0e-10, pin 1 axial 1.4e-10 N: all within 1e-9 x P. MET. Each pin's
  `PinReaction`: axis z, shear 1166.666667 N / 2166.666667 N, the radial direction, the axial force.
- Free modes in words: one frictionless pin "free to slide along z", "free to rotate about the axis along z through
  (15.000, 15.000, 2.500)"; the pin with axial held: the turn only; two pins held: none; a pin and a roller on x = 80:
  "free to slide along z". `run` refuses `Unconstrained` with the same words.
- Rotated plate (one rigid rotation, axis (0.3, −0.5, 0.8), 0.7 rad): R u against u_rot 3.40e-12, reactions 4.88e-13, the
  fitted axis × R z 1.18e-16, its line off R (15, 15, 2.5) by 8.56e-16 mm; the modes name the moved axis (0.2678, 0.2912,
  −0.9184) and a point on it. Against the seat's bound 1e-12 (lame.rs's rotated study): reactions and axis MET,
  displacements **MISS** (3.4 times; two envelope solves at rounding of a 12,609-DOF thin plate, residuals 3.0e-12 and
  2.8e-12). Pinned 1e-11.

### 1.5 Refusals (tests/supports_refuse.rs, tests/refuse.rs)

Each prints its Display line: NotCylindrical (a plane: "the face is planar"; the cone: "a node lies 1.0000000000000018e0 mm
off the best-fit cylinder"), MovedOffAxis (0.785 rad), MovedFree (y), NonFinite (support 0), LoadOnSupport (a pin's face,
a moved face), NoLoad (a moved support that does not move and no load), SupportsConflict ("supports 0 and 1 hold node 50
to displacements 1e-1 mm apart"), RollerNotPlanar on the cone (refuse.rs, PIN EDIT 1). The legal case: hole 2 slid
0.01 mm along its axis with no load runs, reactions ±457.887 N, U = ½ Σ r · u.

### 1.6 Heap

stream_peak.rs (unedited): the three studies' heap peaks 12,025,331 / 2,832,638 / 16,678,902, exactly SR1342's pins. A
first cut allocated one `Option<Cylinder>` per support for every study and measured +72 bytes on the cantilever (red);
the fits are now allocated at the first fitted cylinder only.

### 1.7 Go-red (gored/)

| table | mutation | rc | restored |
|---|---|---|---|
| cylinder_fit | the residual decision against 10 mm instead of Tol.lin | 101 | byte-identical |
| cylinder_fit (not red, kept) | planarity-first removed: the cap and the quarter annulus's y = 0 face are still refused, by the singular circle fit (a plane's normals leave the axis free in its own plane) — planarity is guarded twice | 0 / 0 | byte-identical |
| lame_bore | a pin's radial direction swapped for the tangential | 101 | byte-identical |
| prescribed | f_free += K_fc u_c (the lift's sign) | 101 | byte-identical |
| two_pins | every pin holds all three directions | 101 | byte-identical |
| pin_modes | a frictionless pin also holds the axial direction | 101 | byte-identical |
| supports_refuse | a prescribed conflict accepted | 101 | byte-identical |

### 1.8 Gates and ledger

`./arroyo gates`: GATES: 25 run 24 green -> FAIL, the one red row deps ("deps-audit --check (policy any): 90 crates, 34
failing"), red at the cut (this diff changes no Cargo.toml or Cargo.lock). ledger-check: GATE-LEDGER RED 2960 before and
2960 after. `cargo check -p fea_core --no-default-features` rc 0.

## 2. Part 2: loads through a pin and off the face (Bearing, Remote, Moment)

### 2.1 (b) Torsion by a `Moment` on the end face (tests/torsion.rs)

Round bar r 5, L 50, root Fixed, T 10,000 N mm. Reference (Saint-Venant, Timoshenko & Goodier §101): J 981.7477 mm⁴,
G 76,923.077 MPa, twist T L / (G J) 6.620846e-3 rad, τ = T r / J 50.9296 MPa.

| h | DOF | twist / closed − 1 | τ (mid-length surface) / closed − 1 | applied force / T | applied moment / T − 1 |
|---|---|---|---|---|---|
| 5 (4 / quarter turn) | 8,568 | −0.0650 % | +0.0065 % | 3.9e-17 | −3.3e-16 |
| 2.5 | 18,204 | −0.0093 % | +0.1618 % | 9.3e-18 | −8.9e-16 |

Target 1 % at the finer level: MET. Roads 2.31e-11 (h 5).

### 2.2 (d) The pin-loaded lug (tests/bearing.rs)

Lug 60 x 20 x 2, hole d 10 at (10, 10), x = 60 Fixed, Bearing (−2000, 0, 0); σ_net 100 MPa; p0 = 4 F / (π d t)
127.3240 MPa (recalled). PCG runs on block-Jacobi here: the default IC(0) breaks down on this lug (h 5: pivot −1.65e6 at
row 1472, refused `IcBreakdown` by name with its way out) — a measured fact, owed below.

| level | h | per quarter turn | DOF | p0 / closed − 1 | p1 / p0 | resultant error / F | axial moment / (F r) | Kt_net |
|---|---|---|---|---|---|---|---|---|
| 0 | 10 | 2 | 2,115 | +3.82e-4 | −1.5e-16 | 1.9e-16 | 7.4e-17 | 2.21541 |
| 1 | 5 | 4 | 6,246 | +2.43e-5 | 2.6e-6 | 1.4e-16 | −1.7e-17 | 2.73243 |
| 2 | 2.5 | 8 | 18,270 | +9.40e-7 | 4.3e-7 | 2.6e-16 | 1.5e-16 | 2.86702 |
| (once) | 1.25 | 16 | 104,505 | +8.93e-8 | −4.7e-9 | 4.7e-16 | 1.0e-15 | 2.89332 |

Resultant and axial moment: rounding on every level (MET). No published lug factor quoted (none recalled with
confidence: said, not invented). By convergence (SR1335 `extrapolate`, observed p): the suite triple 10 / 5 / 2.5:
observed p 3.4288, extrapolated Kt_net 2.91885, estimate 1.808 % on the finest, monotone: **MET** (p in 1.5..3.5,
estimate < 2 %). The finer triple 5 / 2.5 / 1.25 (measured once, 475 s at its finest): observed p 4.7475, extrapolated
2.89457, estimate 0.043 %: **MISS** of the rate band (not widened): the observed rate is not settled over these levels.
The finest value 2.89332 lies inside the suite triple's bound (|2.91885 − 2.89332| = 0.0255 against 0.0518, asserted).

### 2.3 (e) A force beyond the tip, and a couple (tests/remote.rs)

Cantilever 10 x 10 x 100, root Fixed; Remote (0, −100, 0) at (5, 5, 150): closed 0.351560 mm (P L³ / 3EI + P a L² / 2EI +
P L / kGA); Moment (5000, 0, 0): 0.150000 mm.

| h | Remote / closed − 1 | Moment / closed − 1 | SR1333 force-only band | resultant errors (force, moment about `at`) |
|---|---|---|---|---|
| 5 | −0.9218 % | −0.7075 % | −1.0813 % | 2.6e-13, 2.5e-13 |
| 10/3 | −0.7519 % | −0.5769 % | −0.8821 % | 3.4e-13, 3.4e-13 |

Within the band at both levels: MET. Roads 8.5e-12 (Remote), 1.2e-11 (Moment).

### 2.4 Refusals (tests/loads_refuse.rs)

FaceSingular ("load 0 on [extrude side 1 0] cannot be carried by that face (no area faces it)": a half hole facing away;
the half facing the force carries −1000 N exactly), BearingAlongAxis ("pushes 10 N along the pin's axis; put that part on
the shoulder face as a force"), NotCylindrical (a bearing on a plane; `bearing_pressure` on the cone, 1.0 mm),
LoadOnSupport (Bearing, Remote, Moment on a pinned face), NonFinite (a bearing's force, a remote point, a moment).

### 2.5 Go-red (gored/)

| table | mutation | rc | restored |
|---|---|---|---|
| torsion | the remote traction without its rotational part (b = 0) | 101 | byte-identical |
| remote | the moment arm reversed ((c − at) × F) | 101 | byte-identical |
| bearing | the bearing traction without its asymmetry term p1 | 101 | byte-identical |
| loads_refuse | the singular 2 x 2 accepted | 101 | byte-identical |

## 3. Part 3: FEA-RESULT-BYTES (the figure a face shows bounds the heap)

### 3.1 What is counted, and how

`Cost.bytes` is the largest stage figure; each stage is checked against the budget before what it counts is allocated.
- EXACT: the resolution vectors (the active connectivity and faces, pre-checked from the mesh's counts; the node frames,
  the prescribed values, the fits and the load lists by their capacities) and the load vector (the BASE); in every solve
  stage the base, the frames' Q list, the held flags, the right-hand side, the prescribed values and K; walk's per-node
  blocks (now one sorted scratch of the most blocks a node holds: Kc bit-identical, stream_identity.rs unchanged); the
  lifting transient (two n-vectors) of a prescribed study; IC(0)'s permuted right-hand side (SR1342 left it out); the
  geom_core road stages as before; in the result stage K, u, K u, the displacement, the Gauss points at their exact count
  (4 or 11 per element), the averaging sums, the nodal stress and its von Mises, the suspect flags, the reactions, the
  coarse flags, and the estimate (offsets, the exactly sized adjacency, the per-node fits SR1335 left out, the recovered
  field, η_e², η_e).
- BY BOUND: one element's transients in the result stage; one patch's scratch (its elements, vertices and their elements,
  each at most the mesh's; its points at most every Gauss point; its normal matrices); the two factor-of-safety note lines
  (256 bytes each); the residual stage after the road (four n-vectors and, on IC(0), the ordering and its right-hand side).
- NOT COUNTED, below every counted stage by construction: the resolution's transients (the roller-edge map, the cylinder
  fits' point lists: O(boundary), alive with the base only), one element's or face's load vector during load assembly,
  the coarse-mesh check's maps (O(boundary), beside K and u only: it now runs before the result vectors exist).

### 3.2 Measured (tests/result_bytes.rs, a counting allocator, this thread's allocations inside `run` only)

| study | road | DOF | heap peak | Cost.bytes | gap |
|---|---|---|---|---|---|
| cantilever h 10 T10 | envelope | 819 | 1,308,387 | 1,328,043 | +1.48 % |
| cantilever h 10 T10 | PCG IC(0) | 819 | 1,144,315 | 1,144,315 | 0.00 % |
| cantilever h 10 T10 | PCG block-Jacobi | 819 | 954,043 | 954,043 | 0.00 % |
| cantilever h 10 T4 | envelope | 165 | 130,805 | 142,334 | +8.10 % |
| cantilever h 5 | envelope | 5,043 | 12,025,331 | 12,106,019 | +0.67 % |
| cantilever h 5 | PCG IC(0) | 5,043 | 8,202,027 | 8,202,027 | 0.00 % |
| transversely isotropic cantilever h 10 | envelope | 819 | 1,308,387 | 1,328,043 | +1.48 % |
| hanging bar h 10 (gravity) | envelope | 819 | 1,308,355 | 1,328,011 | +1.48 % |
| Lamé h 5 | envelope | 1,470 | 2,832,638 | 2,856,158 | +0.82 % |
| Lamé h 5 | PCG IC(0) | 1,470 | 1,997,886 | 1,997,886 | 0.00 % |
| Kirsch h 7.86 | PCG IC(0) | 12,366 | 16,678,902 | 16,678,902 | 0.00 % |
| bore-held Lamé h 5 | envelope | 5,850 | 16,243,746 | 16,337,346 | +0.57 % |
| bore-held Lamé h 5 | PCG IC(0) | 5,850 | 8,384,226 | 8,384,226 | 0.00 % |
| quarter, roller on the bore h 5 | envelope | 1,470 | 2,718,598 | 2,742,118 | +0.86 % |
| torsion h 5 | PCG IC(0) | 8,568 | 14,334,896 | 14,334,896 | 0.00 % |
| bar moved 0.1 | envelope | 5,043 | 11,888,643 | 11,969,331 | +0.67 % |
| bar moved 0.1 | PCG IC(0) | 5,043 | 8,152,171 | 8,152,171 | 0.00 % |
| guided cantilever h 5 | PCG IC(0) | 5,043 | 8,152,171 | 8,152,171 | 0.00 % |
| two pins h 5 | PCG IC(0) | 12,609 | 18,541,057 | 18,541,057 | 0.00 % |
| hole slid 0.01, no load | PCG IC(0) | 12,609 | 18,518,673 | 18,518,673 | 0.00 % |
| lug h 10 | envelope | 2,115 | 4,076,195 | 4,110,035 | +0.82 % |
| lug h 10 | PCG block-Jacobi | 2,115 | 2,441,715 | 2,441,715 | 0.00 % |
| lug h 5 | PCG block-Jacobi | 6,246 | 7,573,734 | 7,573,734 | 0.00 % |
| remote h 5 | PCG IC(0) | 5,043 | 8,202,027 | 8,202,027 | 0.00 % |
| moment h 5 | PCG IC(0) | 5,043 | 8,202,027 | 8,202,027 | 0.00 % |

25 studies: the heap never above Cost.bytes; largest gap 8.10 % (the 165-DOF T4 study, where the fixed bounds weigh
most), pinned 9 %; every PCG road EXACT; every envelope road 0.57 to 1.48 % over the heap. BEFORE (SR1342 §5): the heap
3.4 / 4.3 / 8.3 % ABOVE Cost.bytes on the cantilever h 5 / Lamé h 5 / Kirsch h 7.86; AFTER: 0.67 % / 0.82 % / 0.00 % at
or below it, the heap peaks themselves unchanged byte for byte (stream_peak.rs, unedited).

The exact boundary (four studies): at budget = Cost.bytes each runs to the same figure; at Cost.bytes − 1 each refuses
`TooLarge` naming Cost.bytes (cantilever h 5 envelope 12,106,019; Lamé h 5 PCG 1,997,886; bar moved PCG 8,152,171; lug
h 10 block-Jacobi 2,441,715), each refusal's heap below its budget.

A measurement note: the first run counted the whole process and one study read 758 bytes over (the test harness's own
thread builds its "running for over 60 seconds" notice while a long test runs); the same study alone in a probe
(probe2) equals its Cost.bytes exactly, and the test now counts the measuring thread inside `run` only.

PIN EDIT 2 (approved): estimate_cost.rs `ACCOUNTED_NOW` 11,624,952 / 2,716,200 / 15,394,864 -> 12,106,019 / 2,856,158 /
16,678,902; its other asserts unchanged.

### 3.3 Go-red (gored/)

| table | mutation | rc | restored |
|---|---|---|---|
| result_bytes | the solve stages without the base | 101 | byte-identical |
| no_std | `use std::vec::Vec` in cylinder.rs under `cargo check --no-default-features` | 101 | byte-identical |

## 4. The final tree

`cargo test --offline --locked --no-fail-fast -p fea_core -p geom_core -p material_core -p volmesh_core -p brep_core
-p sketch_core -p mesh_core`, default thread count, three runs (after-cargo-test-A/B/C.txt): each rc 0, 95 binaries,
284 passed / 0 failed / 0 ignored (brep 55, fea 79, geom 44, material 19, mesh 30, sketch 20, volmesh 37); against the
baseline's 271 names none missing and 13 added, all fea_core. Every existing fea_core test passes unedited apart from the
two approved pin edits (refuse.rs `a_roller_on_a_curved_face_refuses`, estimate_cost.rs `ACCOUNTED_NOW`).
`cargo check -p fea_core --no-default-features` rc 0 (go-red gored/12).

Owed (named, not built): FEA-PUSH (a frictionless push: a planar face moved along its normal with the lateral freedom
kept; the free-tip 3 E I δ / L³ case and a ν > 0 bar with free ends need it), FEA-CONTACT (a real pin with clearance),
FEA-LUG-REFERENCE (a published lug factor checked against its document), FEA-IC0-LUG (IC(0) breaks down on the 2 mm lug
at h 5; block-Jacobi carries it), DOC-STUDY (D4) and FACE-STUDY (F4) to name the new supports and loads.
