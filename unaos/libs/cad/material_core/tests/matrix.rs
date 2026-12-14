// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGMATERIALS (LEDGER SR1323): the compliance and stiffness matrices against their closed forms, positive
//! definiteness against the closed-form condition, reciprocity, and the Bond rotation.

use geom_core::{Mat3, Quat, Vec3};
use material_core::{
    Basis, Field, Isotropic, Library, Material, MaterialError, Model, Provenance, Sourced, Transverse, Unit, Voigt6,
    rotate_stiffness,
};

fn s(v: f64, u: Unit) -> Option<Sourced> {
    Sourced::new(v, u, Basis::Measured, "test fixture", Provenance::Recalled).ok()
}

/// A transversely isotropic fixture (MPa): E_xy, E_z, nu_xy, nu_xz, G_xz.
fn ti(exy: f64, ez: f64, nxy: f64, nxz: f64, gxz: f64) -> Material {
    Material {
        id: "ti-fixture".into(),
        model: Model::Transverse(Transverse {
            young_xy: s(exy, Unit::MPa),
            young_z: s(ez, Unit::MPa),
            poisson_xy: s(nxy, Unit::One),
            poisson_xz: s(nxz, Unit::One),
            shear_xz: s(gxz, Unit::MPa),
            ..Transverse::default()
        }),
    }
}

fn iso(e: f64, nu: f64) -> Material {
    Material {
        id: "iso-fixture".into(),
        model: Model::Isotropic(Isotropic { young: s(e, Unit::MPa), poisson: s(nu, Unit::One), ..Isotropic::default() }),
    }
}

fn mul(a: &Voigt6, b: &Voigt6) -> Voigt6 {
    let mut o = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            o[i][j] = (0..6).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

/// max |a - b| / max |b|.
fn rel6(a: &Voigt6, b: &Voigt6) -> f64 {
    let scale = b.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    let mut d = 0.0f64;
    for i in 0..6 {
        for j in 0..6 {
            d = d.max((a[i][j] - b[i][j]).abs());
        }
    }
    d / scale
}

fn ident_err(a: &Voigt6) -> f64 {
    let mut d = 0.0f64;
    for i in 0..6 {
        for j in 0..6 {
            d = d.max((a[i][j] - if i == j { 1.0 } else { 0.0 }).abs());
        }
    }
    d
}

/// The isotropic stiffness in the bulk / shear form (Timoshenko & Goodier §6): K = E / (3 (1 - 2nu)), G = E / (2 (1 +
/// nu)), C11 = K + 4G/3, C12 = K - 2G/3, C44 = G — different arithmetic from the core's Lamé form.
fn kg_reference(e: f64, nu: f64) -> Voigt6 {
    let k = e / (3.0 * (1.0 - 2.0 * nu));
    let g = e / (2.0 * (1.0 + nu));
    let mut c = [[0.0; 6]; 6];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = if i == j { k + 4.0 * g / 3.0 } else { k - 2.0 * g / 3.0 };
        }
        c[i + 3][i + 3] = g;
    }
    c
}

/// Isotropic C against K / G closed form, and C S = I, for S235 and 6061-T6 (the library) and a fixture.
/// Measured: rel(C, ref) at most 2.1e-16, max |C S - I| at most 2.2e-16; pinned 4.5e-16 and 4.5e-16.
#[test]
fn isotropic_stiffness_is_the_closed_form_and_inverts_the_compliance() {
    let lib = Library::builtin();
    let mats = [lib.get("steel-s235").unwrap().clone(), lib.get("al-6061-t6").unwrap().clone(), iso(1000.0, -0.2)];
    let (mut wr, mut wi) = (0.0f64, 0.0f64);
    for m in &mats {
        let e = m.field(Field::Young).unwrap().value();
        let nu = m.field(Field::Poisson).unwrap().value();
        let c = m.stiffness().unwrap().value;
        let sm = m.compliance().unwrap().value;
        let r = rel6(&c, &kg_reference(e, nu));
        let i = ident_err(&mul(&c, &sm));
        eprintln!("matrix: {} rel(C, K/G) {:e}  |CS-I| {:e}", m.id, r, i);
        wr = wr.max(r);
        wi = wi.max(i);
        assert!(r < 4.5e-16, "{}: {:e}", m.id, r);
        assert!(i < 4.5e-16, "{}: {:e}", m.id, i);
    }
    eprintln!("matrix: isotropic worst rel {:e} |CS-I| {:e}", wr, wi);
}

/// The eigenvalues of the isotropic C are {G, G, G, 2G, 2G, 3K} (the shear block G; the normal block 2G twice and 3K
/// on (1, 1, 1)), by geom_core's jacobi_sym. Measured max rel 2.2e-16, pinned 4.5e-16.
#[test]
fn isotropic_eigenvalues_are_the_bulk_and_shear_moduli() {
    let lib = Library::builtin();
    let m = lib.get("steel-s235").unwrap();
    let c = m.stiffness().unwrap().value;
    let flat: Vec<f64> = c.iter().flatten().copied().collect();
    let (vals, _) = geom_core::linalg::jacobi_sym(&flat, 6);
    let (e, nu) = (210000.0, 0.3);
    let g = e / (2.0 * (1.0 + nu));
    let k3 = e / (1.0 - 2.0 * nu);
    let want = [g, g, g, 2.0 * g, 2.0 * g, k3];
    let mut worst = 0.0f64;
    for (v, w) in vals.iter().zip(want.iter()) {
        worst = worst.max(((v - w) / w).abs());
    }
    eprintln!("matrix: eigenvalues {:?} worst rel {:e}", vals, worst);
    assert!(worst < 4.5e-16);
}

/// Transversely isotropic: the compliance entries are Jones's definitions (§2.4), the reciprocal relation nu_zx =
/// nu_xz E_z / E_xy holds, C S = I, and in the isotropic limit C is the isotropic closed form.
/// Measured: |CS - I| at most 1.8e-15 over the fixtures, the limit rel 4.2e-16; pinned 2.7e-15 and 9e-16.
#[test]
fn transverse_compliance_and_stiffness() {
    let (exy, ez, nxy, nxz, gxz) = (3000.0, 2200.0, 0.35, 0.3, 900.0);
    let m = ti(exy, ez, nxy, nxz, gxz);
    let sm = m.compliance().unwrap().value;
    assert_eq!(sm[0][0], 1.0 / exy);
    assert_eq!(sm[2][2], 1.0 / ez);
    assert_eq!(sm[0][1], -nxy / exy);
    assert_eq!(sm[0][2], -nxz / exy);
    assert_eq!(sm[3][3], 1.0 / gxz);
    assert_eq!(sm[5][5], 2.0 * (1.0 + nxy) / exy);
    // Reciprocity: S31 = -nu_zx / E_z with nu_zx = nu_xz E_z / E_xy.
    let nu_zx = -sm[2][0] * ez;
    assert!(((nu_zx - nxz * ez / exy) / nu_zx).abs() < 1e-15);

    let mut worst = 0.0f64;
    for f in [m, ti(1000.0, 500.0, 0.3, 0.8, 300.0), ti(181000.0, 10300.0, 0.28, 0.02, 7170.0), ti(10.0, 1e4, -0.5, 0.01, 2.0)] {
        let c = f.stiffness().unwrap().value;
        let sm = f.compliance().unwrap().value;
        let e = ident_err(&mul(&c, &sm)).max(ident_err(&mul(&sm, &c)));
        eprintln!("matrix: transverse {:?} |CS-I| {:e}", f.field(Field::YoungXy).unwrap().value(), e);
        worst = worst.max(e);
        assert!(e < 2.7e-15, "{:e}", e);
    }
    eprintln!("matrix: transverse worst |CS-I| {:e}", worst);

    // The isotropic limit: E_xy = E_z = E, nu_xy = nu_xz = nu, G_xz = E / (2 (1 + nu)).
    let (e, nu) = (70000.0, 0.33);
    let lim = ti(e, e, nu, nu, e / (2.0 * (1.0 + nu))).stiffness().unwrap().value;
    let r = rel6(&lim, &kg_reference(e, nu));
    eprintln!("matrix: isotropic limit rel {:e}", r);
    assert!(r < 9e-16, "{:e}", r);
}

/// Positive definiteness: the closed-form condition for transverse isotropy about z (Jones §2.4.3 specialised:
/// moduli > 0, -1 < nu_xy < 1, (1 - nu_xy) - 2 nu_xz² E_z / E_xy > 0) agrees with the core's jacobi_sym check on
/// fixtures 1 % either side of each boundary; outside is refused `NotPositiveDefinite`.
#[test]
fn positive_definiteness_matches_the_closed_form_condition() {
    let closed = |exy: f64, ez: f64, nxy: f64, nxz: f64| nxy > -1.0 && nxy < 1.0 && (1.0 - nxy) - 2.0 * nxz * nxz * ez / exy > 0.0;
    let (exy, ez, nxy): (f64, f64, f64) = (1000.0, 500.0, 0.3);
    let nb = ((1.0 - nxy) * exy / (2.0 * ez)).sqrt();
    let mut cases = vec![];
    for f in [0.99, 1.01] {
        cases.push((exy, ez, nxy, nb * f));
        cases.push((exy, ez, nxy, -nb * f));
    }
    for f in [0.99, 1.01] {
        cases.push((exy, ez, f, 0.01));
        cases.push((exy, ez, -f, 0.01));
    }
    for (a, b, c, d) in cases {
        let m = ti(a, b, c, d, 300.0);
        let want = closed(a, b, c, d);
        let got = m.check();
        eprintln!("matrix: pd nu_xy {} nu_xz {:.6} closed {} core {:?}", c, d, want, got.is_ok());
        if want {
            assert_eq!(got, Ok(()));
        } else {
            assert!(matches!(got, Err(MaterialError::NotPositiveDefinite { .. })), "{:?}", got);
            assert!(matches!(m.stiffness(), Err(MaterialError::NotPositiveDefinite { .. })));
        }
    }
}

/// Reciprocity: every complete entry's S and C are symmetric bitwise (the check refuses `NotReciprocal` otherwise).
#[test]
fn compliance_and_stiffness_are_symmetric_bitwise() {
    let lib = Library::builtin();
    let mut mats: Vec<Material> = lib.iter().filter(|m| m.stiffness().is_ok()).cloned().collect();
    assert_eq!(mats.len(), 2, "s235 and 6061-T6 carry every elastic constant");
    mats.push(ti(3000.0, 2200.0, 0.35, 0.3, 900.0));
    mats.push(iso(1000.0, 0.49));
    for m in mats {
        for x in [m.compliance().unwrap().value, m.stiffness().unwrap().value] {
            for i in 0..6 {
                for j in 0..6 {
                    assert_eq!(x[i][j].to_bits(), x[j][i].to_bits(), "{} ({}, {})", m.id, i, j);
                }
            }
        }
    }
    // An entry missing an elastic constant refuses by name.
    for id in ["steel-a36", "ss-304", "brass-c360", "pla", "petg", "abs", "pa6"] {
        let e = lib.get(id).unwrap().stiffness().unwrap_err();
        assert!(matches!(e, MaterialError::MaterialField { .. }), "{}: {:?}", id, e);
    }
}

/// The Bond rotation: the isotropic C is invariant under any rotation; the transverse C is invariant under rotation
/// about its axis z; a quarter turn about x maps the material's z onto the part's -y, so C' is C with the y and z
/// indices exchanged (Voigt 2 <-> 3, 5 <-> 6), exactly (the matrix entries are 0 and 1).
/// Measured: isotropic rel 2.1e-16, about z rel 2.3e-16; pinned 4.5e-16.
#[test]
fn bond_rotation() {
    let q = Quat::from_axis_angle(Vec3::new(1.0, 2.0, 3.0), 0.7).unwrap();
    let r = Mat3::from_quat(q).unwrap();
    let c = Library::builtin().get("steel-s235").unwrap().stiffness().unwrap().value;
    let e = rel6(&rotate_stiffness(&c, &r), &c);
    eprintln!("matrix: isotropic rotated rel {:e}", e);
    assert!(e < 4.5e-16);

    let t = ti(3000.0, 2200.0, 0.35, 0.3, 900.0).stiffness().unwrap().value;
    let rz = Mat3::from_quat(Quat::from_axis_angle(Vec3::Z, 0.7).unwrap()).unwrap();
    let e = rel6(&rotate_stiffness(&t, &rz), &t);
    eprintln!("matrix: transverse about z rel {:e}", e);
    assert!(e < 4.5e-16);

    // Quarter turn about x: e_y -> e_z, e_z -> -e_y.
    let rx = Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::new(0.0, -1.0, 0.0));
    let got = rotate_stiffness(&t, &rx);
    let p = [0usize, 2, 1, 3, 5, 4];
    for i in 0..6 {
        for j in 0..6 {
            assert_eq!(got[i][j], t[p[i]][p[j]], "({}, {})", i, j);
        }
    }
    // The rotated matrix stays positive definite: the material's stiff axis now lies along y.
    assert!(got[1][1] < got[0][0] && got[2][2] == t[0][0]);
}
