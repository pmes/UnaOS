// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUG-HOLE-FEATURE (LEDGER SR1560, condition 8): a plate with a `hole` in tension, studied through the document. The plate
//! is W 40 wide, 160 long, t 4 thick, the hole d 8 in its middle, one end held, pulled at the other. The peak at the hole's
//! edge is said against Heywood's fit of Howland's finite-width solution, gross section: Kt = (2 + (1 - d/W)^3) / (1 -
//! d/W) = 3.14 at d/W 0.2 (Kirsch's infinite plate: 3), with fea_core's patch gap and its own sentences.

use doc_core::{Limits, Solved, Tol, read, replay, solve_study};

const F: f64 = 1600.0;

/// A plate W 40 wide: its length, thickness and hole.
#[derive(Clone, Copy)]
struct Plate {
    l: f64,
    t: f64,
    d: f64,
}
/// The measured case, and a shorter, thicker plate whose study fits the dev profile.
const THIN: Plate = Plate { l: 160.0, t: 4.0, d: 8.0 };
const SHORT: Plate = Plate { l: 80.0, t: 8.0, d: 12.0 };

impl Plate {
    fn nominal(&self) -> f64 {
        F / (40.0 * self.t)
    }
    fn heywood(&self) -> f64 {
        let k: f64 = 1.0 - self.d / 40.0;
        (2.0 + k.powi(3)) / k
    }
}

fn plate(p: Plate, h: f64, quarter: u32) -> String {
    let Plate { l, t, d } = p;
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x={l} y=0
point c sketch=s1 x={l} y=40
point d sketch=s1 x=0 y=40
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude plate sketch=s1 outer=l1 dir=[0 0 1] length={t}
hole h1 on=plate face=[extrude cap_end 0 0] at=[{} 20] d={d} depth=thru
material m1 of=plate lib=steel-s235
study t1 of=plate h={h} quarter={quarter}
support root study=t1 kind=fixed face=[swept extrude l4]
load pull study=t1 face=[swept extrude l2] force=[{F} 0 0]
",
        l / 2.0
    )
}

fn solve(pl: Plate, h: f64, quarter: u32, check: u64) -> Solved {
    let d = read(&plate(pl, h, quarter)).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let t0 = std::time::Instant::now();
    let s = solve_study(&r.studies[0], Limits { elements: 400_000, bytes: 1 << 31, check_dofs: check }, Tol::default()).unwrap_or_else(|e| panic!("{e}"));
    let p = &s.peak;
    println!(
        "h {h} quarter {quarter}: {} DOF, {:.1} s; peak {:.3} MPa at ({:.2}, {:.2}, {:.2}), Kt {:.4} against Heywood {:.4} ({:+.2} %), patch gap {:.2} %",
        3 * s.mesh.mesh().nodes.len(),
        t0.elapsed().as_secs_f64(),
        p.peak,
        p.at.x,
        p.at.y,
        p.at.z,
        p.peak / pl.nominal(),
        pl.heywood(),
        100.0 * (p.peak / pl.nominal() / pl.heywood() - 1.0),
        100.0 * p.patch_gap
    );
    for x in p.sentences() {
        println!("  {x}");
    }
    s
}

/// The peak is on the hole's edge (a mid node on the true circle), across the pull, within `band` of Heywood.
fn at_the_hole(s: &Solved, p: Plate, band: f64) {
    let at = s.peak.at;
    let r = (at.x - p.l / 2.0).hypot(at.y - 20.0);
    assert!((r - p.d / 2.0).abs() < 1e-6 && (at.x - p.l / 2.0).abs() < 0.2 * p.d, "the peak is on the hole's edge, across the pull: {at:?}");
    let k = s.peak.peak / p.nominal();
    assert!((k / p.heywood() - 1.0).abs() < band, "Kt {k} against {}", p.heywood());
}

#[test]
#[ignore = "release: three levels"]
fn a_plate_with_a_hole_in_tension_levels() {
    for (h, q) in [(16.0, 4), (8.0, 4), (8.0, 8), (4.0, 8), (4.0, 16)] {
        let s = solve(THIN, h, q, 40_000);
        at_the_hole(&s, THIN, 0.03);
    }
}

/// The dev-profile case: d / W 0.3, 9,237 DOF, about 6 s; Kt 3.392 against 3.347 (measured 1.4 % over).
#[test]
fn a_hole_in_tension_peaks_at_its_edge() {
    let s = solve(SHORT, 20.0, 3, 0);
    at_the_hole(&s, SHORT, 0.03);
    assert!(s.peak.patch_gap < 0.05 && s.peak.singular.is_none());
    assert!(s.peak.sentences()[0].starts_with("the recovered and reported peaks agree within"));
}
