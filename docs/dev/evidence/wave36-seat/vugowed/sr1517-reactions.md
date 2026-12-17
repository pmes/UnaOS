# SR1517 FEA-REACTIONS — the force each support carries, in newtons

## fea_core tests/reactions.rs (dev): the three closed cases and the touching supports
    weight 0.7700850000000001 N: Vec3 { x: 6.918528250299261e-13, y: 0.7700849999988754, z: -2.8416435871037038e-12 }
        "reaction at ROOT: 0.7701 N [0 0.7701 0] N on the part; its moment 38.5 N mm [-38.5 0 0] N mm about (5, 5, 0) mm",
        "balance: the loads [0 -0.7701 0] N and the reactions above [0 0.7701 0] N sum to 3.1e-12 N; their moments about (5, 5, 50) mm sum to 3.1e-10 N mm",
    test the_bar_under_its_own_weight_hangs_on_its_clamp ... ok
        "reaction at ROOT: 1000 N [0 1000 0] N on the part; its moment 100000 N mm [-100000 0 0] N mm about (5, 5, 0) mm",
        "balance: the loads [0 -1000 0] N and the reactions above [0 1000 0] N sum to 1.2e-8 N; their moments about (5, 5, 50) mm sum to 1.1e-6 N mm",
    test the_cantilever_clamp_carries_the_load_and_its_moment ... ok
        "reaction at ROOT: 1000 N [-16 1000 0] N on the part; its moment 101100 N mm [-100000 -100 -15000] N mm about (5, 5, 0) mm",
        "reaction at SIDE: 15.63 N [15.63 0 0] N on the part; its moment 15030 N mm [0 -680 15010] N mm about (0, 5, 50) mm",
        "ROOT and SIDE share 5 nodes: their reaction is counted on ROOT, the first in the study",
        "balance: the loads [0 -1000 0] N and the reactions above [0 1000 0] N sum to 3.6e-8 N; their moments about (5, 5, 50) mm sum to 5.4e-7 N mm",
    test touching_supports_say_whose_nodes_they_are ... ok
        "reaction at PIN1: 1167 N [0 -1167 0] N on the part; its moment 0.3759 N mm [0.1225 -0.3554 0] N mm about (15, 15, 2.5) mm",
        "PIN1 as a pin (axis [0 0 1]): 1167 N across the axis and 0 N along it",
        "reaction at PIN2: 2167 N [0 2167 0] N on the part; its moment 0.3759 N mm [-0.1225 0.3554 0] N mm about (45, 15, 2.5) mm",
        "PIN2 as a pin (axis [0 0 1]): 2167 N across the axis and 0 N along it",
        "balance: the loads [0 -1000 0] N and the reactions above [0 1000 0] N sum to 7.7e-9 N; their moments about (40, 15, 2.5) mm sum to 1.9e-7 N mm",
    test two_pins_carry_the_statics_in_words ... ok
    test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.04s

## go-red: support 0's force said reversed (alone): all four red, the touching case by the balance alone; reverted, sha256 checked
        "balance: the loads [0 -1000 0] N and the reactions above [31 -1000 0] N sum to 2.0e3 N; their moments about (5, 5, 50) mm sum to 5.4e-7 N mm",
    thread 'touching_supports_say_whose_nodes_they_are' (15186) panicked at unaos/libs/cad/fea_core/tests/reactions.rs:113:5:
    balance 2.0002441656386047e3 N, 5.40234400071854e-7 N mm
                force: Vec3 {
                about: Vec3 {
                moment: Vec3 {
        balance: Balance {
            centre: Vec3 {
            applied_force: Vec3 {
            applied_moment: Vec3 {
            reaction_force: Vec3 {
            reaction_moment: Vec3 {
        "balance: the loads [0 -1000 0] N and the reactions above [0 -1000 0] N sum to 2.0e3 N; their moments about (5, 5, 50) mm sum to 1.1e-6 N mm",
    thread 'the_cantilever_clamp_carries_the_load_and_its_moment' (15185) panicked at unaos/libs/cad/fea_core/tests/reactions.rs:39:5:
    Vec3 { x: -1.8938379753308254e-9, y: -999.9999999940025, z: 9.822485935728764e-9 }
    weight 0.7700850000000001 N: Vec3 { x: -6.918528250299261e-13, y: -0.7700849999988754, z: 2.8416435871037038e-12 }
        "balance: the loads [0 -0.7701 0] N and the reactions above [0 -0.7701 0] N sum to 1.5e0 N; their moments about (5, 5, 50) mm sum to 3.1e-10 N mm",
    thread 'the_bar_under_its_own_weight_hangs_on_its_clamp' (15184) panicked at unaos/libs/cad/fea_core/tests/reactions.rs:89:5:
    -0.7700849999988754 against 0.7700850000000001
        "balance: the loads [0 -1000 0] N and the reactions above [0 3333 0] N sum to 2.3e3 N; their moments about (40, 15, 2.5) mm sum to 1.9e-7 N mm",
    thread 'two_pins_carry_the_statics_in_words' (15187) panicked at unaos/libs/cad/fea_core/tests/reactions.rs:65:5:
    R1y 1166.6666666668918
    test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.86s

## vugface_core tests/study_forces.rs: n on the lug at 960x600 and 640x480; a buckling result prints no reaction line
    test n_says_the_lugs_reactions_and_comes_back ... ok
    test a_buckling_result_prints_no_reactions ... ok
    test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 16.39s

## frames (vessels/vug-view tests/owed_frames.rs): frames/21a-lug-reactions, 21b-lug-reactions-640x480 (SR1517), 22-pulled-rod-check-cost (SR1519: the direct check's stated cost while it runs)
