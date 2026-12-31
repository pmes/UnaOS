# SR1407 FEAROUNDHOLE: the road by cost, the shifted IC(0), the stop seam (geom_core + fea_core)

Branch exec-rmbp-vugstudy, from 39b60fe3d. Design and every measurement table: design-round.md (MEASURE: PASS, eight
conditions). Raw probe logs: round/ (the probe source round/measure-probe.rs.txt, never committed as a test; a counting
global allocator and wall time; release and dev stated per line; each started at load < 6).

## What changed

- geom_core linalg:
  - `EnvelopeFactor::plan` states the factor's cost before its values exist: the RCM order, the envelope, the
    multiply-adds Σ w_i² / 2, and the bytes.
  - `factor_watched` builds the factor from the plan; it is the factor, value for value (tests/plan_watch.rs).
  - `solve_pcg_watched` takes IC(0)'s shift schedule explicitly and reports `Solution::shift`.
  - `SolveRefusal::Stopped`.
  - `factor` and `solve_pcg` are the watched fns with a watch that always continues. `solve_pcg` still refuses
    `IcBreakdown` and never shifts: tests/sparse.rs:342 and Kershaw's matrix in tests/sparse_parts.rs:122 are unchanged
    and pass.
- fea_core:
  - `ENVELOPE_FLOPS` = 2e9, its derivation table in its doc comment. `choose_road` takes the envelope only when the
    plan's multiply-adds are at most that AND its bytes fit.
  - `IC0_SHIFTS` = [0, 1e-3, 1e-2, 1e-1], with the shift used reported in `Cost::shift`.
  - `run_watched(study, watch)`, with `Progress { stage, fraction, work }` and `Progress::words()`. A forced envelope
    states its predicted multiply-adds and their time class before the factor starts.
  - `FeaError::Stopped { stage }`.

## Condition 2: the O1 pin list (sent to `main` before this commit): EMPTY

A temporary probe, removed before this commit, sat in fea_core's Auto branch. It fired exactly where the old rule took
the envelope and the new one takes PCG (bytes fit, cost past 2e9). There it solved the envelope too and panicked naming
the test and |u_pcg − u_env|. `cargo test -p fea_core -p doc_core --no-fail-fast` (one thread, load 4.93 at start): 67
binaries, 236 passed, 0 failed, and the probe never fired. No existing test's road changes and no number moves
(o1-probe.txt).

## Condition 3: the boundary through real studies (tests/road_cost.rs)

The plain cantilever, 10 x 10 x 100, swept:

| h | DOF | plan multiply-adds | Auto road |
|---|---|---|---|
| 3.1 | 21,105 | 1.8125e9 | Envelope |
| 3.05 | 21,909 | 2.0211e9 | PCG IC(0), 432 iterations |

The h 3.05 study forced onto the envelope:
- It states "factoring the stiffness (the direct solve), 0 % (about 2.0e9 multiply-adds: minutes)" before the factor
  starts.
- It agrees with Auto's PCG answer: energy 2.5e-10 relative (within BALANCE_REL 1e-9), displacement 1.1e-10 relative.

The exact boundary is the `choose_road` unit test: 2e9 admits the envelope, one ulp past it takes PCG.

## The shift on the SR1349 lug (tests/road_cost.rs)

At h 5 with 4 segments per quarter turn, PCG IC(0) holds at shift 1e-3: 572 iterations, max |u_pcg − u_env| /
max |u_env| = 1.7e-10. Without the shift it breaks down at row 1472 (the go-red). FEA-IC0-LUG closes.

## Condition 5: stop (tests/stop.rs, one test in its own binary with a counting allocator)

Plain cantilever at h 3.5, dev profile:

| stop inside | returned after the stop | watch asked again | heap against the pre-run level |
|---|---|---|---|
| Assembling | 0.0000 s | 0 times | +0 bytes |
| Factoring | 0.0000 s | 0 times | +0 bytes |
| Iterating | 0.0000 s | 0 times | +0 bytes |
| Recovering | 0.0000 s | 0 times | +0 bytes |

A full run reports the stages in order. Within a stage the fraction never decreases; the factor and iteration end at
1. The stage words read, for example, "factoring the stiffness (the direct solve), 41 % (about 7.6e8 multiply-adds:
seconds)".

## Condition 4: FEA-ENVELOPE-DRIFT, owed

A FORCED envelope on the round-hole bar at h 5 (441.6 M profile, 1.8e12 multiply-adds) took 1,345 s and 3.7 GB in
release, then refused `Unbalanced`: the reactions miss the load by 8.6e-9, past 1e-9. With SR1408's mesh (3.6e11) it was
220 s, then `Unbalanced` 5.6e-9. Auto no longer takes it. A person who forces it is told the cost up front:
`Progress::work`, "tens of minutes or more".

## Go-reds (each applied, run, reverted; sr1407-gored-*.txt; the trap-reverting script gored1407.sh)

- The cost condition removed from `choose_road`: road_cost fails ("Auto past the cost never starts the factor").
- `IC0_SHIFTS` all zero: road_cost's lug fails, `Solve(IcBreakdown { pivot: 1472, value: -1647614.58 })`.
- The factor's stop check disabled: stop.rs fails (the factor ran on, and the study stopped in Recovering).

## Runs by name (R143)

- geom_core: plan_watch 3, sparse 9, sparse_parts 3, sparse_budget 1, sparse_parts_bytes 1, dense_bits 2, linalg 5.
- fea_core: road_cost 2, stop 1, auto_road 2, precond 2.
- fea_core and doc_core whole: the condition-2 probe run, 236 passed.

Full suites run once at SR1410.
