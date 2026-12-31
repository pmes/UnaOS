# SR1518 FEA-THERMAL — a uniform temperature change as a load

## fea_core tests/thermal.rs (dev): the closed cases
    test every_stress_is_made_in_one_place ... ok
    hydrostatic -630 MPa: worst miss 7.958078640513122e-13
    test the_box_on_rollers_is_hydrostatic ... ok
    test what_cannot_take_a_temperature_refuses_by_name ... FAILED
    alpha 1.2e-5: peak 1.3507350444226304e-8 MPa, tip Vec3 { x: 2.7858407141937312e-12, y: 3.788456776524102e-12, z: 0.12000000000029214 }, side Vec3 { x: 0.011999999999956627, y: 0.0, z: 0.0 }
    test the_free_bar_grows_and_holds_no_stress ... ok
    tip Vec3 { x: 2.171609980765631e-11, y: 8.824598099890313e-12, z: 1.000000000000959 } side Vec3 { x: 0.050000000000021416, y: 0.0, z: 0.0 }
    test a_transverse_bar_grows_by_its_own_two_figures ... ok
    sigma_zz -252 MPa: worst miss 3.6018832361151e-10
    roller 0: Vec3 { x: -4.864307769486779e-10, y: -2.580636435740651e-10, z: 25199.999999999993 }
    roller 1: Vec3 { x: 0.0, y: 0.0, z: -25199.99999999995 }
    thread 'the_bar_between_rollers_is_pressed_by_e_alpha_dt' (6446) panicked at unaos/libs/cad/fea_core/tests/thermal.rs:84:5:
    test the_bar_between_rollers_is_pressed_by_e_alpha_dt ... FAILED
        the_bar_between_rollers_is_pressed_by_e_alpha_dt
    test result: FAILED. 4 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.70s
    test every_stress_is_made_in_one_place ... ok
    test the_box_on_rollers_is_hydrostatic ... ok
    test what_cannot_take_a_temperature_refuses_by_name ... ok
    test the_bar_between_rollers_is_pressed_by_e_alpha_dt ... ok
    test the_free_bar_grows_and_holds_no_stress ... ok
    test a_transverse_bar_grows_by_its_own_two_figures ... ok
    test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.66s

## go-red: result.rs's nodal average back to D strain (alone): the source scan and both stressed cases red; reverted, sha256 checked
        "element.rs:193: s += d[r][m] * (strain[m] - thermal[m]);",
    thread 'every_stress_is_made_in_one_place' (6580) panicked at unaos/libs/cad/fea_core/tests/thermal.rs:183:5:
        "element.rs:193: s += d[r][m] * (strain[m] - thermal[m]);",
    hydrostatic -630 MPa: worst miss 6.300000000000007e2
    thread 'the_box_on_rollers_is_hydrostatic' (6582) panicked at unaos/libs/cad/fea_core/tests/thermal.rs:107:5:
    -630: 630.0000000000007
    sigma_zz -252 MPa: worst miss 6.300000000003602e2
    thread 'the_bar_between_rollers_is_pressed_by_e_alpha_dt' (6581) panicked at unaos/libs/cad/fea_core/tests/thermal.rs:77:5:
    uniform -252: 630.0000000003602
    test result: FAILED. 3 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.73s

## the screen (vugface_core tests/study_forces.rs)
        "a uniform temperature change of 100 K, expanding 0.000012 per K (steel-s235, recalled): the factor of safety compares with the strength at room temperature; a lower strength when hot is not modelled",
        "reaction at lo: 25200 N [0 0 25200] N on the part; its moment 0.00000001795 N mm [0.0000000046 -0.00000001734 0.00000000074] N mm about (5, 5, 0) mm",
        "reaction at hi: 25200 N [0 0 -25200] N on the part; its moment 0.000000009246 N mm [0.000000004254 -0.000000008209 0] N mm about (5, 5, 100) mm",
    test the_heated_bar_says_its_temperature_and_its_rollers ... ok
    test n_says_the_lugs_reactions_and_comes_back ... ok
    test a_buckling_result_prints_no_reactions ... ok
    test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 18.42s

## frames: 23a-heated-bar, 23b-heated-bar-reactions, 23c-buckling-with-a-temperature-refused (frames/)

Buckling with a temperature: REFUSED by name (TemperatureInKind), condition 4's second arm: the bar between rollers held by the 3-2-1 corners has no clean Euler effective length to pin, so a pinned figure would be a figure of the support model, not of the closed case. A frequency study with a temperature is refused the same way.
