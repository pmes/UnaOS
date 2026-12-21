# SR1519 FEA-CHECK-CAP — the direct check's own cap, measured

Release, this seat's 4-core box (load about 2 from another executor). tests/sr1519_measure.rs with CHECK_FLOPS lifted to 1e12 for the measure only; then CHECK_FLOPS = 7.5e9.

## the measure (per factor: the stated multiply-adds and its seconds; factor 0 at a million times the loads refuses a pivot early)
    CHECK_FLOPS 1e12, ENVELOPE_FLOPS 7e8
    == rod 10 x 10 x 100 h 5: 4.01 s, counted heap 14328923 B
      5043 DOF, stated 14328411 B (-0.00 %), checked Some(Checked { below: 578930.7901889986, by: Some(578976.5582053995), factors: 20, widest: 380, dofs: 5043, steps: 300, worst: 6.333308835261979e-6 })
      the forward search 3.38 s; the check 0.63 s, 20 factors
      factor 0: stated 6.697e7 multiply-adds, 0.011 s (6.021e9 a second)
      factor 1: stated 6.697e7 multiply-adds, 0.037 s (1.800e9 a second)
      factor 2: stated 6.697e7 multiply-adds, 0.037 s (1.828e9 a second)
      factor 3: stated 6.697e7 multiply-adds, 0.037 s (1.814e9 a second)
      factor 4: stated 6.697e7 multiply-adds, 0.037 s (1.835e9 a second)
      factor 5: stated 6.697e7 multiply-adds, 0.037 s (1.832e9 a second)
      factor 6: stated 6.697e7 multiply-adds, 0.037 s (1.825e9 a second)
      factor 7: stated 6.697e7 multiply-adds, 0.011 s (5.917e9 a second)
      factor 8: stated 6.697e7 multiply-adds, 0.013 s (4.991e9 a second)
      factor 9: stated 6.697e7 multiply-adds, 0.037 s (1.803e9 a second)
      factor 10: stated 6.697e7 multiply-adds, 0.016 s (4.117e9 a second)
      factor 11: stated 6.697e7 multiply-adds, 0.034 s (1.982e9 a second)
      factor 12: stated 6.697e7 multiply-adds, 0.036 s (1.844e9 a second)
      factor 13: stated 6.697e7 multiply-adds, 0.036 s (1.835e9 a second)
      factor 14: stated 6.697e7 multiply-adds, 0.037 s (1.794e9 a second)
      factor 15: stated 6.697e7 multiply-adds, 0.037 s (1.832e9 a second)
      factor 16: stated 6.697e7 multiply-adds, 0.037 s (1.830e9 a second)
      factor 17: stated 6.697e7 multiply-adds, 0.037 s (1.831e9 a second)
      factor 18: stated 6.697e7 multiply-adds, 0.037 s (1.820e9 a second)
      factor 19: stated 6.697e7 multiply-adds, 0.035 s (1.930e9 a second)
    == rod 10 x 10 x 100 h 4: 14.52 s, counted heap 41999618 B
      11322 DOF, stated 41999106 B (-0.00 %), checked Some(Checked { below: 36050.51460884674, by: Some(36053.36462230576), factors: 20, widest: 728, dofs: 11322, steps: 300, worst: 5.698350813670003e-8 })
      the forward search 10.62 s; the check 3.91 s, 20 factors
      factor 0: stated 4.860e8 multiply-adds, 0.023 s (2.078e10 a second)
      factor 1: stated 4.860e8 multiply-adds, 0.218 s (2.231e9 a second)
      factor 2: stated 4.860e8 multiply-adds, 0.216 s (2.255e9 a second)
      factor 3: stated 4.860e8 multiply-adds, 0.216 s (2.246e9 a second)
      factor 4: stated 4.860e8 multiply-adds, 0.019 s (2.544e10 a second)
      factor 5: stated 4.860e8 multiply-adds, 0.217 s (2.240e9 a second)
      factor 6: stated 4.860e8 multiply-adds, 0.191 s (2.539e9 a second)
      factor 7: stated 4.860e8 multiply-adds, 0.216 s (2.249e9 a second)
      factor 8: stated 4.860e8 multiply-adds, 0.217 s (2.238e9 a second)
      factor 9: stated 4.860e8 multiply-adds, 0.216 s (2.249e9 a second)
      factor 10: stated 4.860e8 multiply-adds, 0.217 s (2.238e9 a second)
      factor 11: stated 4.860e8 multiply-adds, 0.216 s (2.250e9 a second)
      factor 12: stated 4.860e8 multiply-adds, 0.217 s (2.241e9 a second)
      factor 13: stated 4.860e8 multiply-adds, 0.217 s (2.239e9 a second)
      factor 14: stated 4.860e8 multiply-adds, 0.220 s (2.208e9 a second)
      factor 15: stated 4.860e8 multiply-adds, 0.216 s (2.252e9 a second)
      factor 16: stated 4.860e8 multiply-adds, 0.216 s (2.250e9 a second)
      factor 17: stated 4.860e8 multiply-adds, 0.216 s (2.254e9 a second)
      factor 18: stated 4.860e8 multiply-adds, 0.216 s (2.245e9 a second)
      factor 19: stated 4.860e8 multiply-adds, 0.205 s (2.370e9 a second)
    == rod 10 x 10 x 100 h 3: 45.31 s, counted heap 112213631 B
      23391 DOF, stated 112213119 B (-0.00 %), checked Some(Checked { below: 151514.5199425864, by: Some(151526.4980911859), factors: 20, widest: 1193, dofs: 23391, steps: 300, worst: 4.594366375545018e-7 })
      the forward search 23.70 s; the check 21.60 s, 20 factors
      factor 0: stated 2.489e9 multiply-adds, 0.407 s (6.116e9 a second)
      factor 1: stated 2.489e9 multiply-adds, 1.125 s (2.212e9 a second)
      factor 2: stated 2.489e9 multiply-adds, 1.109 s (2.244e9 a second)
      factor 3: stated 2.489e9 multiply-adds, 1.117 s (2.229e9 a second)
      factor 4: stated 2.489e9 multiply-adds, 1.107 s (2.249e9 a second)
      factor 5: stated 2.489e9 multiply-adds, 1.105 s (2.253e9 a second)
      factor 6: stated 2.489e9 multiply-adds, 1.123 s (2.216e9 a second)
      factor 7: stated 2.489e9 multiply-adds, 1.124 s (2.214e9 a second)
      factor 8: stated 2.489e9 multiply-adds, 1.104 s (2.255e9 a second)
      factor 9: stated 2.489e9 multiply-adds, 1.124 s (2.215e9 a second)
      factor 10: stated 2.489e9 multiply-adds, 1.170 s (2.128e9 a second)
      factor 11: stated 2.489e9 multiply-adds, 1.081 s (2.303e9 a second)
      factor 12: stated 2.489e9 multiply-adds, 1.107 s (2.248e9 a second)
      factor 13: stated 2.489e9 multiply-adds, 1.128 s (2.206e9 a second)
      factor 14: stated 2.489e9 multiply-adds, 1.116 s (2.230e9 a second)
      factor 15: stated 2.489e9 multiply-adds, 1.092 s (2.280e9 a second)
      factor 16: stated 2.489e9 multiply-adds, 1.108 s (2.247e9 a second)
      factor 17: stated 2.489e9 multiply-adds, 1.147 s (2.171e9 a second)
      factor 18: stated 2.489e9 multiply-adds, 1.121 s (2.220e9 a second)
      factor 19: stated 2.489e9 multiply-adds, 1.090 s (2.283e9 a second)
    == rod 10 x 10 x 100 h 2.5: 104.72 s, counted heap 214652211 B
      37179 DOF, stated 214651699 B (-0.00 %), checked Some(Checked { below: 191777.9920126817, by: Some(191793.15323476994), factors: 20, widest: 1511, dofs: 37179, steps: 300, worst: 6.978949926416929e-7 })
      the forward search 43.53 s; the check 61.19 s, 20 factors
      factor 0: stated 7.409e9 multiply-adds, 0.473 s (1.568e10 a second)
      factor 1: stated 7.409e9 multiply-adds, 3.887 s (1.906e9 a second)
      factor 2: stated 7.409e9 multiply-adds, 3.775 s (1.963e9 a second)
      factor 3: stated 7.409e9 multiply-adds, 3.699 s (2.003e9 a second)
      factor 4: stated 7.409e9 multiply-adds, 3.719 s (1.993e9 a second)
      factor 5: stated 7.409e9 multiply-adds, 0.413 s (1.792e10 a second)
      factor 6: stated 7.409e9 multiply-adds, 3.112 s (2.381e9 a second)
      factor 7: stated 7.409e9 multiply-adds, 0.649 s (1.142e10 a second)
      factor 8: stated 7.409e9 multiply-adds, 3.798 s (1.951e9 a second)
      factor 9: stated 7.409e9 multiply-adds, 3.410 s (2.173e9 a second)
      factor 10: stated 7.409e9 multiply-adds, 3.675 s (2.016e9 a second)
      factor 11: stated 7.409e9 multiply-adds, 3.469 s (2.136e9 a second)
      factor 12: stated 7.409e9 multiply-adds, 3.494 s (2.121e9 a second)
      factor 13: stated 7.409e9 multiply-adds, 3.660 s (2.025e9 a second)
      factor 14: stated 7.409e9 multiply-adds, 3.439 s (2.155e9 a second)
      factor 15: stated 7.409e9 multiply-adds, 3.138 s (2.361e9 a second)
      factor 16: stated 7.409e9 multiply-adds, 2.992 s (2.476e9 a second)
      factor 17: stated 7.409e9 multiply-adds, 3.609 s (2.053e9 a second)
      factor 18: stated 7.409e9 multiply-adds, 3.494 s (2.121e9 a second)
      factor 19: stated 7.409e9 multiply-adds, 3.284 s (2.256e9 a second)
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 168.61s

## after (CHECK_FLOPS 7.5e9): kinds_buckling dev 12 passed (67.48 s whole binary), release ignored 2 passed
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-dev.log:h 3.5: [
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-dev.log:    "it does not buckle below 351,700 times these loads; somewhere above that the check stops holding, and whether that is a buckle of the part or only of a held edge could not be told",
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-dev.log:259 stated progress calls over 20 factors; the check made 20; work 1.0010935e6
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-dev.log:test result: ok. 12 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 67.48s
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-rel.log:h 3: 23391 DOF, Checked { below: 151514.5199425864, by: Some(151526.4980911859), factors: 20, widest: 1193, dofs: 23391, steps: 300, worst: 4.594366375545018e-7 }, counted 112213119 stated 112213119
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-rel.log:    "it does not buckle below 151,500 times these loads; somewhere above that the check stops holding, and whether that is a buckle of the part or only of a held edge could not be told",
    /root/unaos-bench/scratch/cloud/wave36/vugowed/cap/kb-rel.log:test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 43.92s

## go-red 1: CHECK_FLOPS back to 7e8 (ENVELOPE_FLOPS) alone: the h 3 rod is refused again; reverted, sha256 checked
    thread 'a_pulled_rod_past_the_static_road_is_checked' (25361) panicked at unaos/libs/cad/fea_core/tests/kinds_buckling.rs:466:75:
    h 3: EigenNotSettled: the search did not settle in 300 steps (its worst residual 5e-7): no frequency or factor is given
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 13 filtered out; finished in 22.74s

## go-red 2: the stated work dropped (work: None) alone: the_check_states_its_cost_and_stops reds; reverted, sha256 checked
    thread 'the_check_states_its_cost_and_stops' (25880) panicked at unaos/libs/cad/fea_core/tests/kinds_buckling.rs:436:125:
    index out of bounds: the len is 0 but the index is 0
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 13 filtered out; finished in 5.85s
