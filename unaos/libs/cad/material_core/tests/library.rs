// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGMATERIALS (LEDGER SR1323): the starting set — every entry passes its checks, carries exactly the fields it can
//! source (each absent field refuses `MaterialField` by name), claims no figure as checked, and the library refuses
//! bad entries by name.

use material_core::{
    Basis, Endurance, Field, Isotropic, Library, Material, MaterialError, Model, Provenance, Sourced, Unit, builtin_materials,
};

use Basis::{Minimum as Min, Typical as Typ};

/// MATERIAL-BOLTS (SR1912): a property class says the least yield and ultimate; class a.b is by its name a x 100 MPa and b tenths of that.
fn class(yields: f64, ultimate: f64) -> Vec<(Field, f64, Unit, Basis)> {
    vec![
        (Field::Density, 7850.0, Unit::KgPerM3, Typ),
        (Field::Young, 210000.0, Unit::MPa, Typ),
        (Field::Poisson, 0.3, Unit::One, Typ),
        (Field::Yield, yields, Unit::MPa, Min),
        (Field::Ultimate, ultimate, Unit::MPa, Min),
        (Field::Expansion, 12.0, Unit::MicroPerK, Typ),
        (Field::Endurance, 0.5 * ultimate, Unit::MPa, Typ),
        (Field::Conductivity, 53.3, Unit::WPerMK, Typ),
        (Field::SpecificHeat, 439.8, Unit::JPerKgK, Typ),
    ]
}

/// (id, the present fields with (published figure, unit, basis)). Every isotropic field not listed must be absent.
/// The figures are the ones the source names (src/library.rs); this table is the independent copy a typo in either
/// would break.
fn expected() -> Vec<(&'static str, Vec<(Field, f64, Unit, Basis)>)> {
    vec![
        (
            "steel-s235",
            vec![
                (Field::Density, 7850.0, Unit::KgPerM3, Typ),
                (Field::Young, 210000.0, Unit::MPa, Typ),
                (Field::Poisson, 0.3, Unit::One, Typ),
                (Field::Yield, 235.0, Unit::MPa, Min),
                (Field::Ultimate, 360.0, Unit::MPa, Min),
                (Field::Expansion, 12.0, Unit::MicroPerK, Typ),
                (Field::Endurance, 180.0, Unit::MPa, Typ),
                (Field::Conductivity, 53.3, Unit::WPerMK, Typ),
                (Field::SpecificHeat, 439.8, Unit::JPerKgK, Typ),
            ],
        ),
        (
            "steel-a36",
            vec![
                (Field::Density, 490.0, Unit::LbPerFt3, Typ),
                (Field::Young, 29000.0, Unit::Ksi, Typ),
                (Field::Poisson, 0.3, Unit::One, Typ),
                (Field::Yield, 36.0, Unit::Ksi, Min),
                (Field::Ultimate, 58.0, Unit::Ksi, Min),
                (Field::Expansion, 6.5e-6, Unit::PerDegF, Typ),
                (Field::Endurance, 29.0, Unit::Ksi, Typ),
            ],
        ),
        (
            "al-6061-t6",
            vec![
                (Field::Density, 2.70, Unit::GPerCm3, Typ),
                (Field::Young, 68.9, Unit::GPa, Typ),
                (Field::Poisson, 0.33, Unit::One, Typ),
                (Field::Yield, 276.0, Unit::MPa, Typ),
                (Field::Ultimate, 310.0, Unit::MPa, Typ),
                (Field::Expansion, 23.6, Unit::MicroPerK, Typ),
                (Field::Endurance, 96.5, Unit::MPa, Typ),
                (Field::Conductivity, 167.0, Unit::WPerMK, Typ),
                (Field::SpecificHeat, 896.0, Unit::JPerKgK, Typ),
            ],
        ),
        (
            "ss-304",
            vec![
                (Field::Density, 8.00, Unit::GPerCm3, Typ),
                (Field::Young, 193.0, Unit::GPa, Typ),
                (Field::Poisson, 0.29, Unit::One, Typ),
                (Field::Yield, 205.0, Unit::MPa, Min),
                (Field::Ultimate, 515.0, Unit::MPa, Min),
                (Field::Expansion, 17.2, Unit::MicroPerK, Typ),
                (Field::Conductivity, 16.2, Unit::WPerMK, Typ),
                (Field::SpecificHeat, 500.0, Unit::JPerKgK, Typ),
            ],
        ),
        ("brass-c360", vec![(Field::Density, 0.307, Unit::LbPerIn3, Typ), (Field::Young, 14000.0, Unit::Ksi, Typ), (Field::Poisson, 0.32, Unit::One, Typ), (Field::Yield, 170.0, Unit::MPa, Min), (Field::Ultimate, 380.0, Unit::MPa, Min), (Field::Expansion, 20.5, Unit::MicroPerK, Typ), (Field::Conductivity, 115.0, Unit::WPerMK, Typ), (Field::SpecificHeat, 380.0, Unit::JPerKgK, Typ)]),
        ("bolt-8-8", class(640.0, 800.0)),
        ("bolt-10-9", class(940.0, 1040.0)),
        ("pla", vec![(Field::Density, 1.24, Unit::GPerCm3, Typ)]),
        ("petg", vec![(Field::Density, 1.27, Unit::GPerCm3, Typ)]),
        ("abs", vec![(Field::Density, 1.04, Unit::GPerCm3, Typ)]),
        ("pa6", vec![(Field::Density, 1.13, Unit::GPerCm3, Typ)]),
    ]
}

#[test]
fn the_starting_set_carries_exactly_its_sourced_fields() {
    let lib = Library::builtin();
    let want = expected();
    assert_eq!(lib.len(), want.len());
    for (m, (id, present)) in lib.iter().zip(want.iter()) {
        assert_eq!(m.id, *id);
        assert_eq!(m.check(), Ok(()), "{} fails its checks", id);
        for &f in m.model.fields() {
            match present.iter().find(|p| p.0 == f) {
                Some(&(_, v, u, b)) => {
                    let s = m.field(f).unwrap_or_else(|e| panic!("{} {}: {:?}", id, f.name(), e));
                    assert_eq!((s.published(), s.unit(), s.basis()), (v, u, b), "{} {}", id, f.name());
                    assert!(!s.source().trim().is_empty());
                }
                None => assert_eq!(
                    m.field(f),
                    Err(MaterialError::MaterialField { id: id.to_string(), field: f }),
                    "{} {} should be absent",
                    id,
                    f.name()
                ),
            }
        }
    }
}

/// MEASURE condition (a): no starting-set figure claims to have been checked against its document; every source line
/// says so; every result built from them reports `recalled`.
#[test]
fn no_builtin_figure_claims_checked() {
    let mut n = 0;
    for m in builtin_materials() {
        for &f in m.model.fields() {
            if let Ok(s) = m.field(f) {
                assert!(s.is_recalled());
                // MATERIAL-POISSON (SR1738): brass's ratio is worked out from its two moduli.
                if f == Field::Poisson && m.id == "brass-c360" {
                    assert!(s.line().ends_with("(derived: from the recalled moduli E and G)"), "{}", s.line());
                    assert!((s.value() - (14000.0 / (2.0 * 5300.0) - 1.0)).abs() < 1e-3);
                    n += 1;
                    continue;
                }
                // FEA-FATIGUE (SR1730): the steels' endurance is derived, and says from what.
                if f == Field::Endurance && m.id != "al-6061-t6" {
                    assert_eq!(s.provenance(), &Provenance::Derived { rule: "half the recalled ultimate".into() }, "{}", m.id);
                    assert_eq!(s.published(), 0.5 * m.field(Field::Ultimate).unwrap().published(), "{}", m.id);
                    assert!(s.line().ends_with("(derived: half the recalled ultimate)"), "{}", s.line());
                } else {
                    assert_eq!(s.provenance(), &Provenance::Recalled, "{} {}", m.id, f.name());
                    assert!(s.line().ends_with("(recalled, not yet checked against the document)"), "{}", s.line());
                }
                n += 1;
            }
        }
    }
    assert_eq!(n, 63);
    let s235 = Library::builtin().get("steel-s235").unwrap().clone();
    assert!(s235.stiffness().unwrap().recalled);
    assert!(s235.density().unwrap().recalled);
    assert_eq!(
        s235.field(Field::Yield).unwrap().line(),
        "235 MPa minimum — EN 1993-1-1 Table 3.1 (S235, t <= 40 mm) (recalled, not yet checked against the document)"
    );
}

/// MATERIAL-BOLTS (SR1912): the two bolt steels against what their class names say (8.8: 800 MPa and 0.8 of it; 10.9: 1000 MPa and 0.9 of it): the
/// standard's own least figures are not under and pass by 4.5 % at the most. An 8.8 bolt over 16 mm wide has its own; no other metal is touched.
#[test]
fn a_bolt_steel_is_what_its_class_says_and_what_its_width_says() {
    let lib = Library::builtin();
    let three = |m: &Material| [Field::Yield, Field::Ultimate, Field::Endurance].map(|f| m.field(f).unwrap().value());
    for (id, a, b, wide) in [("bolt-8-8", 800.0, 0.8, [660.0, 830.0, 415.0]), ("bolt-10-9", 1000.0, 0.9, [940.0, 1040.0, 520.0])] {
        let m = lib.get(id).unwrap();
        for d in [6.0, 16.0, 16.001, 24.0] {
            let it = m.in_bolt(d);
            assert_eq!(it.check(), Ok(()));
            let [y, u, _] = three(&it);
            assert!((1.0..1.045).contains(&(u / a)) && (1.0..1.045).contains(&(y / (a * b))), "{id}: {y} and {u}");
            assert_eq!(three(&it), if d > 16.0 { wide } else { three(m) }, "{id} {d}");
        }
    }
    for m in lib.iter().filter(|m| m.id != "bolt-8-8") {
        assert_eq!(m.in_bolt(30.0), *m);
    }
}

/// A figure checked against its document: the line names who and when, and a result built only from checked figures
/// is not `recalled`.
#[test]
fn a_checked_figure_is_reported_checked() {
    let chk = || Provenance::Checked { by: "test fixture".into(), date: "2026-12-03".into() };
    let s = |v: f64, u: Unit| Sourced::new(v, u, Typ, "test fixture", chk()).ok();
    let m = Material {
        id: "checked".into(),
        model: Model::Isotropic(Isotropic {
            young: s(200.0, Unit::GPa),
            poisson: s(0.3, Unit::One),
            ..Isotropic::default()
        }),
    };
    assert!(!m.stiffness().unwrap().recalled);
    assert_eq!(
        m.field(Field::Young).unwrap().line(),
        "200 GPa typical — test fixture (checked against the document by test fixture on 2026-12-03)"
    );
    assert_eq!(
        Sourced::new(1.0, Unit::MPa, Typ, "x", Provenance::Checked { by: "".into(), date: "d".into() }),
        Err(MaterialError::EmptySource { what: "checked by" })
    );
    assert_eq!(
        Sourced::new(1.0, Unit::MPa, Typ, "x", Provenance::Checked { by: "b".into(), date: " ".into() }),
        Err(MaterialError::EmptySource { what: "checked date" })
    );
}

/// Shear modulus: derived G = E / (2 (1 + nu)) against the figure the same source family publishes.
/// EN 1993-1-1 §3.2.6 prints "G = E / 2(1 + nu) ≈ 81 000 N/mm²": derived 80 769.2 MPa, rel 0.285 % (the print's
/// rounding to two figures). ASM Handbook Vol. 2 prints 26 GPa for 6061-T6: derived 25 902.3 MPa, rel 0.376 %.
/// Measured, pinned at 0.4 %.
#[test]
fn derived_shear_modulus_agrees_with_the_published_figure() {
    let lib = Library::builtin();
    for (id, published) in [("steel-s235", 81000.0), ("al-6061-t6", 26000.0)] {
        let g = lib.get(id).unwrap().shear_modulus().unwrap();
        let e = ((g.value - published) / published).abs();
        eprintln!("library: {} G derived {} MPa vs published {} rel {:e}", id, g.value, published, e);
        assert!(e < 0.004, "{}: {} vs {}", id, g.value, published);
        assert!(g.recalled);
    }
    // Absent nu: the derivation refuses by name.
    assert_eq!(
        Material { id: "no-ratio".into(), model: Model::Isotropic(Isotropic { young: Sourced::new(1.0, Unit::GPa, Typ, "test fixture", Provenance::Recalled).ok(), ..Isotropic::default() }) }.shear_modulus(),
        Err(MaterialError::MaterialField { id: "no-ratio".into(), field: Field::Poisson })
    );
}

#[test]
fn library_lookup_and_add_refuse_by_name() {
    let mut lib = Library::builtin();
    assert_eq!(lib.get("unobtainium"), Err(MaterialError::UnknownMaterial { id: "unobtainium".into() }));
    let s235 = lib.get("steel-s235").unwrap().clone();
    assert_eq!(lib.add(s235.clone()), Err(MaterialError::Duplicate { id: "steel-s235".into() }));
    assert_eq!(
        s235.field(Field::YoungZ),
        Err(MaterialError::FieldNotInModel { id: "steel-s235".into(), field: Field::YoungZ })
    );
    // Peter's own material is data: added, then found.
    let mut mine = s235;
    mine.id = "my-bar-stock".into();
    assert_eq!(lib.add(mine), Ok(()));
    assert_eq!(lib.get("my-bar-stock").unwrap().id, "my-bar-stock");
    assert_eq!(lib.len(), 12);
}

/// Every out-of-range user entry is refused by name, never stored.
#[test]
fn bad_entries_are_refused_by_name() {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Typ, "test fixture", Provenance::Recalled).ok();
    let mk = |m: Isotropic| Material { id: "bad".into(), model: Model::Isotropic(m) };
    let id = || String::from("bad");
    let mut lib = Library::new();

    let nu_half = mk(Isotropic { young: s(200.0, Unit::GPa), poisson: s(0.5, Unit::One), ..Isotropic::default() });
    assert_eq!(lib.add(nu_half), Err(MaterialError::PoissonBounds { id: id(), field: Field::Poisson, value: 0.5 }));
    let nu_low = mk(Isotropic { poisson: s(-1.0, Unit::One), ..Isotropic::default() });
    assert_eq!(nu_low.check(), Err(MaterialError::PoissonBounds { id: id(), field: Field::Poisson, value: -1.0 }));

    let e_neg = mk(Isotropic { young: s(-1.0, Unit::GPa), ..Isotropic::default() });
    assert_eq!(e_neg.check(), Err(MaterialError::NonPhysical { id: id(), field: Field::Young, value: -1000.0 }));

    let weak = mk(Isotropic { yield_strength: s(300.0, Unit::MPa), ultimate: s(250.0, Unit::MPa), ..Isotropic::default() });
    assert_eq!(weak.check(), Err(MaterialError::UltimateBelowYield { id: id(), yield_mpa: 300.0, ultimate_mpa: 250.0 }));

    // Negative expansion: refused, and the refusal says the library does not model it (MEASURE condition (d)).
    let cte = mk(Isotropic { expansion: s(-1.0, Unit::MicroPerK), ..Isotropic::default() });
    let err = cte.check().unwrap_err();
    assert_eq!(err, MaterialError::NonPhysical { id: id(), field: Field::Expansion, value: -1e-6 });
    let text = format!("{}", err);
    assert!(text.contains("this library does not model a thermal expansion at or below zero"), "{}", text);

    assert!(matches!(
        Sourced::new(f64::NAN, Unit::MPa, Typ, "test fixture", Provenance::Recalled),
        Err(MaterialError::NonFinite { .. })
    ));
    assert!(matches!(
        Sourced::new(1e308, Unit::Msi, Typ, "test fixture", Provenance::Recalled),
        Err(MaterialError::NonFinite { .. })
    ));
    assert_eq!(
        Sourced::new(1.0, Unit::MPa, Typ, "  ", Provenance::Recalled),
        Err(MaterialError::EmptySource { what: "source" })
    );
    // FEA-FATIGUE (SR1730): an endurance at the ultimate, or for too few cycles.
    for (strength, cycles, value) in [(250.0, 1e6, 250.0), (100.0, 1e3, 1e3), (100.0, f64::INFINITY, f64::INFINITY)] {
        let e = Endurance { strength: s(strength, Unit::MPa).unwrap(), cycles, limit: true };
        let m = mk(Isotropic { ultimate: s(250.0, Unit::MPa), endurance: Some(e), ..Isotropic::default() });
        assert_eq!(m.check(), Err(MaterialError::NonPhysical { id: id(), field: Field::Endurance, value }));
    }
    assert_eq!(
        Sourced::new(1.0, Unit::MPa, Typ, "x", Provenance::Derived { rule: " ".into() }),
        Err(MaterialError::EmptySource { what: "rule" })
    );
    assert!(lib.is_empty());
}
