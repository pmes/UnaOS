# FEA-KINDS MEASURE (SR1491-SR1495): natural frequencies and linear buckling, prototyped in a test file

The prototype is `unaos/libs/cad/fea_core/tests/sr1491_kinds.rs`, an `#[ignore]`d release test that is never on a
shipped path. It is driven by `KINDS_CASE` = beams | freefree | plate | columns | strip | cost, with `KINDS_H` (and
`KINDS_COST_H` as `h:quarter` for the lug). The raw rows are in `measure/`, one file per run.

What it builds beside fea_core's own K (`assemble`, T10):

- **The consistent T10 mass**, rho ∫ N_a N_b dV, integrated with TET11 (degree 4: exact on a straight T10).
- **The geometric stiffness** of the static stress field, ∫ ∇N_a · σ ∇N_b dV, integrated with TET5.
- **LOBPCG** (Knyazev 2001), with the basis B-orthonormalised each step (Hetmaniuk-Lehoucq 2006):
  - preconditioned by one geom_core smoothed-aggregation V-cycle on the constrained K, or on K + σM when the part is
    free;
  - held rows projected out;
  - for a part with no support, the six rigid-body motions deflated.
- **Block inverse (subspace) iteration** with SA-PCG inner solves, as the comparison.
- **Buckling** on the pencil (Kg, K), λ = −1/ν.

The start block is splitmix64 from the fixed seed 0x5EED_1491: the same bits on every run.

Steel throughout: E 200000 MPa, ν 0.3, ρ 7.85e-9 t/mm³ (7850 kg/m³). The stop is the normwise backward error
η = ‖r‖∞ / ((‖A‖∞ + |λ| ‖B‖∞) ‖x‖∞) ≤ 1e-12, except for the first sweep, which used the relative residual 1e-6.

## Closed forms

The bars are 10 x 10.

| case | reference | h | FE against reference |
|---|---|---|---|
| cantilever L 400, bending pairs 1 / 2 / 3 | Euler-Bernoulli (β L = 1.8751, 4.6941, 7.8548) | 5 / 3.33 / 2.5 | +0.127 −0.158 −0.615 / +0.095 −0.193 −0.653 / +0.082 −0.206 −0.667 % |
| simply supported L 400, pairs 1 / 2 / 3 | Timoshenko, exact quartic (κ 0.850) | 2.5 | +0.002 / +0.008 / +0.019 % (Euler-Bernoulli: −0.10 / −0.41 / −0.91 %) |
| free-free bar L 100, first axial | Rayleigh-Love (lateral inertia) | 2.5 | −0.0004 % |
| free-free bar, first torsion | Saint-Venant, J = 0.1406 a⁴ | 2.5 | +0.07 % |
| free-free bar, first bending (L/b 10, stocky) | Euler-Bernoulli | 2.5 | −3.35 % (shear and rotary inertia: why the proofs use slender bars) |
| cantilever square plate 100 x 100 x 4 | Leissa thin plate λ² = 3.4917 | 10 / 5 / 3.33 | −0.07 / −0.42 / −0.63 % |
| Euler column fixed-free, L 200 | π²EI / 4L² | 5 / 3.33 / 2.5 | +0.150 / +0.084 / +0.058 % |
| Euler column pinned-pinned, L 200 | π²EI / L² | 5 / 3.33 / 2.5 | −1.009 / −0.883 / −0.774 % (against Engesser's shear-corrected load: −0.15 % at 2.5) |
| plate strip 200 x 50 x 2, edge faces held in z, uniaxial compression | 4π²D / b² | 5 / 3.33 / 2.5 | −2.12 / −2.27 / −2.25 % (against Mindlin-corrected: −1.37 %) |
| the same strip, only mid-thickness edge nodes held | 4π²D / b² | 5 / 2.5 | −0.39 / −1.15 %, drifting down |

**The free bar's rigid motions.** The six rigid modes have Rayleigh quotients of about 1e-4 1/s². The first elastic
mode is about 1e9 1/s². The gap is 12 decades.

**Pairs.** They come out as pairs: the cantilever pair splits 4e-5 relative at h 5, and the others split 2e-6 to 4e-5.
The strip's two lowest buckling modes are 5 % apart, so they are not a pair.

**Effective masses.** On the cantilever's pairs they are 61.3 / 18.8 / 6.5 %, the textbook values.

**"Simply supported" in 3D.** A held line of nodes is a singular support in 3D, so the mid-thickness strip has no
converged answer. The tests use the face-held support and say so.

## Convergence

**Frequencies.** Every frequency fell monotonically with h on every mesh: the beams, the plate, the bar and the lug,
the lug including curved elements. This is the Rayleigh-Ritz bound: with a conforming T10, consistent mass and exact
integration, the FE value is at or above the true value of the meshed shape.

The rates in h:

- the simply supported beam's first mode, about h^4.5;
- the cantilever's first mode, about h^1.5 (the clamped edge's singularity, as with stress).

**Buckling factors.** These are not one-sided: the fixed-free factor fell with h, the pinned-pinned one rose.

## Cost: the lug, 6 modes

The lug is 60 x 20 x 10 with a hole of radius 5, the face x = 60 clamped. Block 10, η ≤ 1e-12.

| DOF | LOBPCG-SA | time | peak heap | subspace iteration (SA-PCG 1e-10) |
|---|---|---|---|---|
| 17,451 | 40 iterations, 390 V-cycles | 4.75 s | 68 MB | 10 outer, 5906 PCG iterations, 33.8 s |
| 46,062 | 41 iterations, 400 V-cycles | 14.0 s | 172 MB | 9 outer, 5557 PCG iterations, 98.4 s |
| 294,627 | 40 iterations, 390 V-cycles | 168 s | 1135 MB | not run |

**Iterations** are flat with size. Both methods give the same frequencies to every printed digit; subspace iteration
is 7x slower.

**Buckling.** The column at 74k DOF takes 3.7 s for the setup (K, the static solve to 1e-12, Kg), then 48-50
iterations forward.

## What the measurement forced

- **The Gram matrices.** With the textbook Gram matrices of [X, W, P], the residual sat at 1 for 300 iterations. The
  fix is an orthonormal basis each step.
- **Images kept by linearity.** Images (A v, B v) kept purely by linearity gave four spurious 0 Hz modes, through
  cancellation. The fix: recompute them for any column that lost more than half its B-norm in orthogonalisation.
- **The stop.** The relative residual ‖r‖ / (‖Kx‖ + λ‖Mx‖) floors at about eps · λmax / λ1 · fill, and that grows
  as h shrinks. The 74k cantilever hit the 300-iteration cap at 3e-6.
  - η is scale-free: the eigenvalues settle to 10 digits at η 2e-11, and η floors at 1e-15 (`measure/eta-cant.txt`).
  - With η ≤ 1e-12 the same run took 47 iterations and 35 s instead of 300 and 226 s, with the same frequencies to 4
    decimals.
- **The reversed load.** A search under the reversed load either never settles (factors 1e6 to 3e11) or settles on a
  corner-of-support artefact. On the pinned-pinned column in tension it settled on 6737, then 2522 (h 3.33, 2.5),
  falling with h.
