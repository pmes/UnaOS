// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MATERIAL-POISSON (SR1738): every metal of the library can be studied. A bar of each pulled by F between frictionless ends: F / A
//! everywhere, it grows by F L / (E A) and thins by nu F / (E A) of its width.

mod bench;

use bench::{mesh, name_where, rect};
use fea_core::{Load, Study, Support, run};
use geom_core::{Tol, Vec3};
use material_core::{Field, Library};

#[test]
fn a_bar_of_every_metal_carries_f_over_a() {
    let (w, l, f) = (10.0f64, 40.0f64, 12_000.0f64);
    let vm = mesh(&rect(w, w), l, 10.0);
    for id in ["steel-s235", "steel-a36", "al-6061-t6", "ss-304", "brass-c360", "bolt-8-8", "bolt-10-9"] {
        let m = Library::builtin().get(id).unwrap().clone();
        let mut s = Study::new(&vm, &m, Tol::DEFAULT);
        for on in [(|x: Vec3| x.z == 0.0) as fn(Vec3) -> bool, |x| x.x == 0.0, |x| x.y == 0.0] {
            s.supports.push(Support::Roller { face: name_where(&vm, on) });
        }
        s.loads.push(Load::Force { face: name_where(&vm, |x| x.z == 40.0), total: Vec3::Z * f });
        let r = run(&s).unwrap_or_else(|e| panic!("{id}: {e}"));
        let (e, nu) = (m.field(Field::Young).unwrap().value(), m.field(Field::Poisson).unwrap().value());
        let far = vm.nodes.iter().position(|x| *x == Vec3::new(w, w, l)).unwrap();
        let (u, sigma) = (r.displacement[far], f / (w * w));
        let off = r.nodal_stress.iter().flat_map(|s| [s[0], s[1], s[2] - sigma, s[3], s[4], s[5]]).fold(0.0f64, |a, b| a.max(b.abs()));
        println!("{id}: {sigma} MPa within {off:.1e}; end {:.9} mm against {:.9}, side {:.9} against {:.9}; recalled {}", u.z, sigma * l / e, u.x, -nu * sigma * w / e, r.recalled);
        assert!(off < 1e-9 * sigma && (u.z * e / (sigma * l) - 1.0).abs() < 1e-10 && (u.x * e / (nu * sigma * w) + 1.0).abs() < 1e-9, "{id}");
        assert!(r.recalled, "{id}: said to be recalled");
    }
}
