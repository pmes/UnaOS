// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGLINALGSPARSE (SR1324), MEASURE condition (a): the dense callers of the one Cholesky loop pair keep their BITS.
//! The bit patterns below were captured at the cut 99a98dab6, BEFORE `factor_by` / `substitute_by` gained the storage
//! accessor (`cargo test -p geom_core --test dense_bits -- --nocapture` printed them; the capture log is in
//! docs/dev/evidence/wave36-seat/vuglinalg/). An index function changes no arithmetic, so every word must still match.

use geom_core::linalg::{cholesky_profile, cholesky_solve, cholesky_substitute};

const M: usize = 6;
const FIRST: [usize; M] = [0, 0, 1, 1, 3, 2];

/// A fixed SPD 6x6 whose entries are not exactly representable sums (so a reordered flop would move a bit): row i is
/// non-zero in columns FIRST[i] ..= i and by symmetry, diagonally dominant.
fn fixed() -> ([f64; M * M], [f64; M]) {
    let mut a = [0.0f64; M * M];
    for i in 0..M {
        for k in FIRST[i]..i {
            let v = 0.3 + 0.1 * (i * 7 + k * 3) as f64 / 9.0;
            a[i * M + k] = v;
            a[k * M + i] = v;
        }
    }
    for i in 0..M {
        let off: f64 = (0..M).filter(|&k| k != i).map(|k| a[i * M + k]).sum();
        a[i * M + i] = off + 1.7 + 0.31 * i as f64;
    }
    let b = [1.1, -2.3, 0.7, 3.9, -0.45, 2.25];
    (a, b)
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn dense_callers_bits_pinned_at_cut() {
    let (a0, b0) = fixed();
    let (mut ad, mut bd) = (a0, b0);
    assert!(cholesky_solve(&mut ad, M, &mut bd));
    let (mut ap, mut bp) = (a0, b0);
    assert!(cholesky_profile(&mut ap, M, &FIRST));
    assert!(cholesky_substitute(&ap, M, &FIRST, &mut bp));
    println!("solve x   = {:#018x?}", bits(&bd));
    println!("solve L   = {:#018x?}", bits(&ad));
    println!("profile x = {:#018x?}", bits(&bp));
    println!("profile L = {:#018x?}", bits(&ap));
    assert_eq!(bits(&bd), SOLVE_X.to_vec(), "cholesky_solve x");
    assert_eq!(bits(&ad), SOLVE_L.to_vec(), "cholesky_solve L");
    assert_eq!(bits(&bp), PROFILE_X.to_vec(), "cholesky_profile x");
    assert_eq!(bits(&ap), PROFILE_L.to_vec(), "cholesky_profile L");
}

/// The second fixture, larger so a changed rounding cannot hide (the 6x6 above survives `s / l` -> `s * (1 / l)`, measured:
/// its few divisions round alike): a 16 x 16 dense SPD from SplitMix64 (BᵀB + 16 I) for `cholesky_solve`, and the same
/// matrix masked to a 16-row envelope with rows up to 9 wide for `cholesky_profile`.
const N2: usize = 16;
const FIRST2: [usize; N2] = [0, 0, 0, 1, 0, 2, 3, 1, 4, 6, 2, 5, 8, 7, 9, 10];

fn fixed2(masked: bool) -> (Vec<f64>, Vec<f64>) {
    let mut rng = geom_core::linalg::SplitMix64::new(0xD15E_B175);
    let bm: Vec<f64> = (0..N2 * N2).map(|_| rng.next_f64() - 0.5).collect();
    let mut a = vec![0.0f64; N2 * N2];
    for i in 0..N2 {
        for j in 0..N2 {
            let mut s = if i == j { 16.0 } else { 0.0 };
            for k in 0..N2 {
                s += bm[k * N2 + i] * bm[k * N2 + j];
            }
            a[i * N2 + j] = s;
        }
    }
    if masked {
        for i in 0..N2 {
            for k in 0..FIRST2[i] {
                a[i * N2 + k] = 0.0;
                a[k * N2 + i] = 0.0;
            }
        }
    }
    let b: Vec<f64> = (0..N2).map(|_| rng.next_f64() * 4.0 - 2.0).collect();
    (a, b)
}

#[test]
fn dense_callers_bits_pinned_at_cut_16() {
    let (mut ad, mut bd) = fixed2(false);
    assert!(cholesky_solve(&mut ad, N2, &mut bd));
    let (mut ap, mut bp) = fixed2(true);
    assert!(cholesky_profile(&mut ap, N2, &FIRST2));
    assert!(cholesky_substitute(&ap, N2, &FIRST2, &mut bp));
    // The lower triangle (inside the envelope for the profile road) is what the factor writes.
    let low = |a: &[f64], first: &dyn Fn(usize) -> usize| -> Vec<u64> {
        (0..N2).flat_map(|i| (first(i)..=i).map(move |k| (i, k))).map(|(i, k)| a[i * N2 + k].to_bits()).collect()
    };
    let (sl, pl) = (low(&ad, &|_| 0), low(&ap, &|i| FIRST2[i]));
    println!("solve16 x   = {:#018x?}", bits(&bd));
    println!("solve16 L   = {:#018x?}", sl);
    println!("profile16 x = {:#018x?}", bits(&bp));
    println!("profile16 L = {:#018x?}", pl);
    assert_eq!(bits(&bd), SOLVE16_X.to_vec(), "cholesky_solve 16 x");
    assert_eq!(sl, SOLVE16_L.to_vec(), "cholesky_solve 16 L");
    assert_eq!(bits(&bp), PROFILE16_X.to_vec(), "cholesky_profile 16 x");
    assert_eq!(pl, PROFILE16_L.to_vec(), "cholesky_profile 16 L");
}

// Captured at 99a98dab6 from a scratch copy of geom_core built from `git show 99a98dab6:` sources (the cut's linalg.rs,
// sha256 eb6501e3...dddef), libm 0.2.16 as the tree's Cargo.lock pins it.
const SOLVE16_X: [u64; 16] = [
    0xbf979a27b200f841, 0x3f8f6396fba11d8a, 0x3f987012b31f0bc7, 0x3f881bfcc0e6627d,
    0x3fb730a3315da96c, 0xbf91c6159f0f0b59, 0xbfb137c5f6ddc704, 0xbfbc34e38e782777,
    0x3fa6061d6587cac3, 0x3f8875e2f1b3195b, 0xbfb31d7088ef80aa, 0x3fa7e01f88155fbf,
    0x3f961da604843bea, 0xbf7dcb49df895a1a, 0x3fb1edc258c8f397, 0x3fb35b4ac9a2bd31,
];
const SOLVE16_L: [u64; 136] = [
    0x40107c775c3e6bc2, 0xbfb15f461a3c0e75, 0x40108e26f3e6299e, 0x3fb3eae7d952b443,
    0x3fb3c0c1fb17ba55, 0x4010d8a1a9ef3b13, 0x3fa2d772e896a4e6, 0x3f965e8201550e0d,
    0xbf8b0da30a22965f, 0x4010942fac1d4a64, 0xbf850459c87d558d, 0x3fa9f0c7ff130b8a,
    0x3f9946881c9a9a7b, 0x3f97c59692fcda17, 0x401099f7a20b586b, 0x3fc75233723c53e2,
    0xbfb80073405b1c2f, 0x3fc28bbd7e416baf, 0xbfb0b49ac91ee44a, 0xbfaa11e3543f121b,
    0x4010a05a2543c0b8, 0xbf5e6ae30d4e78c8, 0xbfc0e1e2cf4ec010, 0xbfbcc0d1037fcfe1,
    0x3f70470493725384, 0x3f73fbee27f37298, 0xbf95304b34d51f11, 0x4010ad96b7f31f78,
    0x3fa9194424cfb565, 0xbfaf5939c75e08e7, 0x3fba16ea3c6074f3, 0x3fc02cd7294e9a08,
    0x3fb39f4b1a90cdad, 0x3fab5c5d2dba98ca, 0x3f9b18bdad447db1, 0x401093e03e0be012,
    0xbfbea9dfa940cfc7, 0x3fc3520bd4e716e0, 0x3f79c72a6d7b9289, 0xbfa0c22f95eeb025,
    0xbf8a6abf320e6b2f, 0xbfc199c25d9833c0, 0xbfc0b519bdaf8421, 0xbfb4bfce9dd0cc64,
    0x401088240d2d61ea, 0x3fb6352f8af5b1c1, 0xbfab0749911dabc3, 0xbfbe4915c43d1209,
    0x3f945269289215b1, 0x3fac1ad3fe860503, 0x3fab53b2e33b97dd, 0x3fc2337e06865963,
    0xbfac20c19b40f819, 0xbfc0171a07cde3ab, 0x4010c40fff290183, 0x3fba0966ef224151,
    0xbfa13e3e3033759c, 0x3fc13977995fb7bd, 0xbf904518d412e8ee, 0xbfafaf2ec6b3059f,
    0x3face4b9e43747ac, 0xbf99c95c77f09b3b, 0xbfb2465b81742852, 0xbf97dce33db39bb7,
    0x3fc04e2ad53c6aba, 0x401095046acb9bad, 0xbfa1bc1d595b9f7a, 0x3fb430f2d186bdd7,
    0x3f82762a67c6c823, 0x3f93939eebd1eb15, 0xbfbb40482f30ac06, 0x3f6d8a0f9e08ccd9,
    0xbfa09f91d487fec4, 0xbfb6bdcd07180c58, 0x3f8b8d394a181a87, 0x3fbee8251b0ced90,
    0x3fbe8b1c46b21c11, 0x401085c785cc6a41, 0xbf9b6cd3627f2e43, 0xbfb47338da74df35,
    0xbfb8accbe825e0c2, 0xbfbb244644ff84aa, 0xbfa04509530a5a6f, 0xbfb4d7b55b696002,
    0x3fa97f32d34040e4, 0xbfa69fc4a920617b, 0x3fb6dc5d74f44eac, 0xbfb3a747c9e05533,
    0xbfa1149ae7e3214b, 0xbf95095a7d6e28e9, 0x4010adcd084be86c, 0xbfaf8887540309e2,
    0x3f9449c2c0602d26, 0xbfc25fc16309705f, 0x3fa3fcfdfc1c24b4, 0xbfb6bd826774774b,
    0xbfbb6be2f71a5667, 0x3fb0e1a7f7053679, 0x3f74d524345137ef, 0x3fa274646f8dc8e4,
    0x3fb6cb320c09515b, 0xbf9090d71ca1c3da, 0x3fb2e53fa4a3c304, 0x3f87acb0ea2674f0,
    0x4010adff3dcd920b, 0xbfc22fedbbb1384d, 0x3fa0ebd5923def64, 0xbfc006e2a268ee82,
    0xbf752507b6ea5808, 0x3f8bd3f1423bbfba, 0xbfcd3229f3926fb0, 0x3fb0701754e4270b,
    0xbf8151e125560874, 0x3fc262ce5b6b51a2, 0xbfb6de9e88fd4371, 0xbfbb80b1070a87cf,
    0xbfb99e2e452cf431, 0x3fb50a5ed2afac8e, 0x3fbd0e5e16fab1a6, 0x4010939c80785981,
    0x3f9a680bb41ac7a2, 0xbf952eda8a00578e, 0x3fbdc51d827f054b, 0x3fa476ed5a9b52ad,
    0x3f700fb022d61b34, 0x3f992bce8d44269b, 0x3f9dfb1be7a96915, 0x3fb820dec4116ba0,
    0xbf9a5dcbec231747, 0x3f8d19b00af2959a, 0x3fa4bbb79f879b19, 0xbf891380675e9030,
    0x3f8a4981f8e30f94, 0x3f925eab6163a04d, 0xbf88b92c155ab94e, 0x40104240d8995d8b,
];
const PROFILE16_X: [u64; 16] = [
    0xbf9ede4d4e44d185, 0x3f94fa71cacaedb3, 0x3f9a122b0237dae2, 0x3f874b4e8b3636f8,
    0x3fb6f52416d18ad1, 0xbf96c43bc363fd6e, 0xbfb109e93ad34305, 0xbfbbe8c04221ae73,
    0x3fa7a2eefba67f11, 0x3f88b6617a529a9a, 0xbfb33f31a799bfba, 0x3fa710e3dd4ae90f,
    0x3f9500919102a442, 0xbf84ea16412c7b79, 0x3fb28b8583f61fc9, 0x3fb29d41c2d28ccf,
];
const PROFILE16_L: [u64; 78] = [
    0x40107c775c3e6bc2, 0xbfb15f461a3c0e75, 0x40108e26f3e6299e, 0x3fb3eae7d952b443,
    0x3fb3c0c1fb17ba55, 0x4010d8a1a9ef3b13, 0x3f95c056666f68c1, 0xbf89a369ab514461,
    0x4010945be1cc0b70, 0xbf850459c87d558d, 0x3fa9f0c7ff130b8a, 0x3f9946881c9a9a7b,
    0x3f97ae4f99444818, 0x401099f7c34fc465, 0x3fc2c1beebabacf5, 0xbfb06c0efcd70511,
    0xbfaae53a1467f5ae, 0x4010a5756e6e3fe5, 0x3f6da807ade4acda, 0x3f655c5ff8ed7991,
    0xbf963dfa2461f0c5, 0x4010b1451664640c, 0xbfafc29300960bf9, 0x3fba533ab7023afc,
    0x3fc03a4f974afc04, 0x3fb397a91bbb2483, 0x3fad18a90562901b, 0x3f9a4f0b0ba2c3e4,
    0x40109415de6aa004, 0xbf8655c728022274, 0xbfc296f7990b5ec2, 0xbfc1554382b47947,
    0xbfb5d9829992733f, 0x40108c5c9af88888, 0x3fc2c745686cdaa1, 0xbfab829dc6fee828,
    0xbfc0e5e74e88884e, 0x4010c773e659990c, 0x3fc162d0f576cc29, 0xbf8f173fba375018,
    0xbfb003c999502dde, 0x3faf77db587ea9b1, 0xbf9c6ca8ca31e896, 0xbfb1e21c9ee5346f,
    0xbf9b9e08fb6582ca, 0x3fc01c14145b934f, 0x40109658b887efb2, 0x3f5a9e480ef73db1,
    0xbfa20f9499be7150, 0xbfb76eae26a5cfb5, 0x3f9195e585f3ca8e, 0x3fbe200501ad50a5,
    0x3fbea717e95e3f37, 0x40108823a87352b5, 0x3fb7014ff716effb, 0xbfb2b510657ba6f8,
    0xbfa2979aba25bdbd, 0xbf95e5457cd69484, 0x4010b2b2ee164f2e, 0xbf4cc16b5bc42404,
    0x3fa449dbb8f53932, 0x3fb76b0924b25dac, 0xbf97d4c2e5e71979, 0x3fb38424414e9b34,
    0x3f91a20194143e7d, 0x4010b3f3c8b16457, 0xbfb806bdf33c3e1d, 0xbfbe943f47f8cb09,
    0xbfb93570fb4d37d7, 0x3fb7ee2418a73a21, 0x3fc04f9891debf3d, 0x4010a09e86f4d9aa,
    0x3fa681e739e75796, 0xbf8dbbddf1155dc4, 0x3f7e6aac4ceae3cc, 0x3f8c76413d668e8f,
    0xbf9308305801b0af, 0x401045ab21bc4ca1,
];

// Captured at 99a98dab6 (pre-edit linalg.rs).
const SOLVE_X: [u64; M] = [
    0x3fe620be7a3032b6, 0xbfec86ea72dbe9b0, 0x3fb937e69a32e431, 0x3fe9fd59a526c084,
    0xbfd2693ef7c0099b, 0x3fd42f307255e89f,
];
const SOLVE_L: [u64; M * M] = [
    0x3ff7102dc1d0ba1c, 0x3fd82d82d82d82d8, 0x0000000000000000, 0x0000000000000000,
    0x0000000000000000, 0x0000000000000000, 0x3fd0c5f2bb80875b, 0x3ffd6470387b248f,
    0x3fdf49f49f49f4a0, 0x3fe2222222222222, 0x0000000000000000, 0x0000000000000000,
    0x0000000000000000, 0x3fd1084bc1fd4ae9, 0x40002fa7cd00ea3e, 0x3fe3333333333334,
    0x0000000000000000, 0x3fe82d82d82d82d8, 0x0000000000000000, 0x3fd3bdfab81fc55f,
    0x3fd061e4f792bf6d, 0x400221534b3adb2f, 0x3fe6c16c16c16c17, 0x3fe93e93e93e93ea,
    0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fd414f9250b0583,
    0x4000bba3694f06af, 0x3fea4fa4fa4fa4fa, 0x0000000000000000, 0x0000000000000000,
    0x3fd7e6539c51378d, 0x3fd394340fa7333d, 0x3fd638ae2c6bfb0a, 0x40025a656a50d858,
];
const PROFILE_X: [u64; M] = [
    0x3fe620be7a3032b6, 0xbfec86ea72dbe9b0, 0x3fb937e69a32e431, 0x3fe9fd59a526c084,
    0xbfd2693ef7c0099b, 0x3fd42f307255e89f,
];
const PROFILE_L: [u64; M * M] = [
    0x3ff7102dc1d0ba1c, 0x3fd82d82d82d82d8, 0x0000000000000000, 0x0000000000000000,
    0x0000000000000000, 0x0000000000000000, 0x3fd0c5f2bb80875b, 0x3ffd6470387b248f,
    0x3fdf49f49f49f4a0, 0x3fe2222222222222, 0x0000000000000000, 0x0000000000000000,
    0x0000000000000000, 0x3fd1084bc1fd4ae9, 0x40002fa7cd00ea3e, 0x3fe3333333333334,
    0x0000000000000000, 0x3fe82d82d82d82d8, 0x0000000000000000, 0x3fd3bdfab81fc55f,
    0x3fd061e4f792bf6d, 0x400221534b3adb2f, 0x3fe6c16c16c16c17, 0x3fe93e93e93e93ea,
    0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fd414f9250b0583,
    0x4000bba3694f06af, 0x3fea4fa4fa4fa4fa, 0x0000000000000000, 0x0000000000000000,
    0x3fd7e6539c51378d, 0x3fd394340fa7333d, 0x3fd638ae2c6bfb0a, 0x40025a656a50d858,
];
