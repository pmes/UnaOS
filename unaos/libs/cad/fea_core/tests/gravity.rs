// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): the body force benchmarks, both in steel-s235 (material_core: E 210000 MPa, nu 0.3,
//! EN 1993-1-1 §3.2.6; density 7850 kg/m³ = 7.85e-9 t/mm³, EN 1991-1-1 Table A.4), g = 9810 mm/s².
//!
//! (b) The cantilever bar (10 x 10 x 100 along z, root CapStart Fixed) under its own weight along −y: w = rho g A; tip
//! deflection w L⁴ / (8 E I) (Euler-Bernoulli) plus the shear term w L² / (2 k G A), k = 5/6 (Roark's Formulas for
//! Stress and Strain, 7th ed., Table 8.1 case 2a, uniform load on a cantilever; the shear term by Timoshenko & Gere);
//! the reactions equal the weight rho g V.
//!
//! (e) The same bar hanging from its top face: CapEnd (z = 100) a roller (the normal DOF), the in-plane slides and the
//! turn about z removed by two Point supports at top corners, gravity along −z. Timoshenko & Goodier, Theory of
//! Elasticity, 3rd ed. §97 (a prismatic bar under its own weight): sigma_zz = rho g z (z up from the free end), the
//! other stresses zero, elongation rho g L² / (2 E); reaction rho g V. The roller holds the top face plane, while the
//! exact solution's top face bulges by nu rho g r² / (2 E) (r the distance from the axis): relative to the elongation
//! that is nu r² / L² <= 0.3 x 50 / 1e4 = 0.15 %, the stated bound of the set-up.

mod bench;

use bench::{G, T, both_roads, face_mean, mean, mesh, name_where, rect, rel, s235, timed};
use fea_core::{Load, Study, Support};
use geom_core::Vec3;

const L: f64 = 100.0;

#[test]
fn cantilever_under_its_own_weight() {
    let mat = s235();
    let e = mat.field(material_core::Field::Young).unwrap().value();
    let nu = mat.field(material_core::Field::Poisson).unwrap().value();
    let rho = mat.density().unwrap().value;
    let (a, i) = (100.0, 10.0f64.powi(4) / 12.0);
    let w = rho * G * a;
    let eb = w * L.powi(4) / (8.0 * e * i);
    let timo = eb + w * L * L / (2.0 * 5.0 / 6.0 * e / (2.0 * (1.0 + nu)) * a);
    let weight = rho * G * a * L;
    println!("gravity cantilever: w {:e} N/mm, Euler-Bernoulli {:e} mm, Timoshenko {:e} mm, weight {:e} N", w, eb, timo, weight);
    println!("| h | tip / Timoshenko - 1 | reaction / weight - 1 |");
    let p = rect(10.0, 10.0);
    let mut out = Vec::new();
    for h in [10.0, 5.0, 10.0 / 3.0] {
        let m = mesh(&p, L, h);
        let root = name_where(&m, |x| x.z == 0.0);
        let tip = name_where(&m, |x| x.z == L);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: root.clone() }];
        s.loads = vec![Load::Gravity { g: Vec3::new(0.0, -G, 0.0) }];
        let r = if h == 10.0 {
            let (re, _, x) = both_roads("gravity cantilever h 10", &s);
            assert!(x <= PIN_ROADS, "roads {}", x);
            let again = timed("gravity determinism", &{
                let mut d = s.clone();
                d.road = fea_core::Road::Envelope;
                d
            })
            .0;
            assert_eq!(bench::bits(&again), bench::bits(&re));
            re
        } else {
            timed(&format!("gravity cantilever h {:.3}", h), &s).0
        };
        let tipw = -face_mean(&m, &tip, &r).y;
        let reac = r.reactions[0].force.y;
        println!("| {:.3} | {:+.4} % | {:+.3e} |", h, 100.0 * (tipw / timo - 1.0), reac / weight - 1.0);
        assert!(r.recalled, "steel-s235's figures are recalled and the result says so");
        out.push((tipw / timo, rel(reac, weight)));
    }
    for (k, &(ratio, rr)) in out.iter().enumerate() {
        assert!((ratio - PIN_TIP[k]).abs() <= 5e-5, "tip ratio {} vs {}", ratio, PIN_TIP[k]);
        assert!(rr <= PIN_REACTION, "reaction rel {}", rr);
    }
}

#[test]
fn bar_hanging_under_its_own_weight() {
    let mat = s235();
    let e = mat.field(material_core::Field::Young).unwrap().value();
    let rho = mat.density().unwrap().value;
    let elong = rho * G * L * L / (2.0 * e);
    let weight = rho * G * 100.0 * L;
    println!("hanging bar: elongation {:e} mm, sigma_zz(50) {:e} MPa, weight {:e} N", elong, rho * G * 50.0, weight);
    println!("| h | elongation / closed form - 1 | mid-height sigma_zz / (rho g 50) - 1 | reaction / weight - 1 |");
    let p = rect(10.0, 10.0);
    let mut out = Vec::new();
    for h in [10.0, 5.0] {
        let m = mesh(&p, L, h);
        let top = name_where(&m, |x| x.z == L);
        let bottom = name_where(&m, |x| x.z == 0.0);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![
            Support::Point { at: Vec3::new(0.0, 0.0, L), axes: [true, true, false] },
            Support::Point { at: Vec3::new(10.0, 0.0, L), axes: [false, true, false] },
            Support::Roller { face: top.clone() },
        ];
        s.loads = vec![Load::Gravity { g: Vec3::new(0.0, 0.0, -G) }];
        let r = if h == 10.0 {
            let (re, _, x) = both_roads("hanging h 10", &s);
            assert!(x <= PIN_ROADS, "roads {}", x);
            re
        } else {
            timed(&format!("hanging h {:.3}", h), &s).0
        };
        let dl = -face_mean(&m, &bottom, &r).z;
        let mids: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].z == 50.0).collect();
        let szz = mean(&mids, |k| r.nodal_stress[k][2]);
        let reac: f64 = r.reactions.iter().map(|x| x.force.z).sum();
        println!("| {:.3} | {:+.3e} | {:+.3e} | {:+.3e} |", h, dl / elong - 1.0, szz / (rho * G * 50.0) - 1.0, reac / weight - 1.0);
        out.push((dl / elong, szz / (rho * G * 50.0), rel(reac, weight)));
    }
    for &(d, sz, rr) in &out {
        assert!((d - 1.0).abs() <= PIN_HANG_ELONG && (sz - 1.0).abs() <= PIN_HANG_SZZ, "hanging {} {}", d, sz);
        assert!(rr <= PIN_REACTION, "reaction rel {}", rr);
    }
}

/// Tip / Timoshenko measured -2.662 %, -1.417 %, -1.160 % (printed), pinned +/- 5e-5. No plan target for (b); against
/// (a)'s 1 % the finest level MISSES by 0.16 % (the fully held root, as in (a), converges from below beam theory).
const PIN_TIP: [f64; 3] = [0.973381, 0.985827, 0.988404];
/// The hanging bar: elongation measured 2e-16 relative at h 10 (the roller-held top did not cost the stated 0.15 % bound:
/// the area-weighted mean over the free end equals the axis formula), mid-height sigma_zz 4.5e-8 at h 10; pinned with margin.
const PIN_HANG_ELONG: f64 = 1e-12;
const PIN_HANG_SZZ: f64 = 1e-6;
/// Reactions vs the weight: measured worst 1.9e-11 (gravity cantilever h 10/3); target 1e-9 MET; pinned 1e-10.
const PIN_REACTION: f64 = 1e-10;
/// Roads: measured 1.5e-11 (cantilever) and 3.7e-10 (hanging bar, h 10).
const PIN_ROADS: f64 = 1e-9;
