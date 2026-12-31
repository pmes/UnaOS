# SR1514 FEA-SLOW-TEST — a_buckle_near_a_held_face_is_reported timed alone and brought under 60 s

All runs alone (one cargo test, --exact), dev profile unless said, machine load about 2 (another executor).

## before (72627c11f + SR1513): 85.46 s alone in dev
    4131 DOF: 83 iterations, 12.58 s, 12881579 bytes; factors [282.3212004524709]; shares [0.9999999999999993]; yield None (withheld true); reversed false
    6804 DOF: 114 iterations, 28.86 s, 12472076 bytes; factors [17.77401689666589]; shares [0.3521056562483941]; yield None (withheld true); reversed false
    9300 DOF: 129 iterations, 43.89 s, 17222860 bytes; factors [17.51889251857125]; shares [0.3295604517579009]; yield None (withheld true); reversed false
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 85.46s

## probe: two coarse flanges (h 5, h 4.5) 57.75 s — too close to the bound; not taken
    4131 DOF: 83 iterations, 15.22 s, 12881579 bytes; factors [282.3212004524709]; shares [0.9999999999999993]; yield None (withheld true); reversed false
    3774 DOF: 123 iterations, 17.01 s, 11071022 bytes; factors [18.17197186791421]; shares [0.3786260851065604]; yield None (withheld true); reversed false
    5301 DOF: 115 iterations, 25.41 s, 19172997 bytes; factors [17.9212587570765]; shares [0.35270309384367693]; yield None (withheld true); reversed false
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 57.75s

## after: the stub and ONE flange at h 4.5, every assertion unchanged: 44.53 s alone in dev
    4131 DOF: 83 iterations, 13.66 s, 12881579 bytes; factors [282.3212004524709]; shares [0.9999999999999993]; yield None (withheld true); reversed false
    5301 DOF: 115 iterations, 30.78 s, 19172997 bytes; factors [17.9212587570765]; shares [0.35270309384367693]; yield None (withheld true); reversed false
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 44.53s

## the full-size case kept as an #[ignore] release measure (a_buckle_near_a_held_face_is_reported_full): 282.32 / 17.774 / 17.519, the same bits as the dev run before
    4131 DOF: 83 iterations, 1.31 s, 12881579 bytes; factors [282.3212004524709]; shares [0.9999999999999993]; yield None (withheld true); reversed false
    6804 DOF: 114 iterations, 3.79 s, 12472076 bytes; factors [17.77401689666589]; shares [0.3521056562483941]; yield None (withheld true); reversed false
    9300 DOF: 129 iterations, 5.69 s, 17222860 bytes; factors [17.51889251857125]; shares [0.3295604517579009]; yield None (withheld true); reversed false
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 10.80s

## the T (a_tee_fin_is_reported_as_a_buckle, unchanged): 6.686 times the loads, 8,580 DOF, share 0.666, reported with the advice line; 38.66 s alone in dev (under the bound, not touched)
    8580 DOF: 143 iterations, 38.60 s, 24959268 bytes; factors [6.686234857951238]; shares [0.6663819664336332]; yield None (withheld true); reversed false
    test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 38.66s

## go-red: fea_core src/kinds.rs:740 LOCAL_SHARE 0.5 -> 0.3 alone (the h 4.5 flange, share 0.353, becomes concentrated): red; reverted, sha256 checked
    thread 'a_buckle_near_a_held_face_is_reported' (18437) panicked at unaos/libs/cad/fea_core/tests/kinds_buckling.rs:283:9:
    flange h 4.5: share 0.35270309384367693
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out; finished in 37.04s
