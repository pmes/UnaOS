// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGMATERIALS (LEDGER SR1323): the unit conversions against NIST SP 811 (2008) Appendix B and the exact definitions,
//! and the round trip of every starting-set figure.

use material_core::{Basis, Field, Isotropic, Material, MaterialError, Model, Provenance, Sourced, Unit, builtin_materials};

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// NIST SP 811 (2008) App. B.8 / B.9 print each factor to 7 significant digits ("6.894 757 E+03"); our factors are the
/// exact defining products, so each differs from the print only by the print's rounding. The bound 5e-7 is half a
/// unit in the 7th digit relative to a leading digit of 1 (the loosest case); measured below at most 2.1e-7.
#[test]
fn factors_match_nist_sp811_appendix_b() {
    // (unit, the NIST figure in SI, what one unit is in SI: Pa or kg/m^3)
    let table: [(Unit, f64, f64); 4] = [
        // pound-force per square inch (psi) -> pascal (Pa): 6.894 757 E+03
        (Unit::Psi, 6.894757e3, Unit::Psi.factor() * 1e6),
        // kip per square inch (ksi) -> pascal: 6.894 757 E+06
        (Unit::Ksi, 6.894757e6, Unit::Ksi.factor() * 1e6),
        // pound per cubic inch -> kilogram per cubic meter: 2.767 990 E+04
        (Unit::LbPerIn3, 2.767990e4, Unit::LbPerIn3.factor() * 1e12),
        // pound per cubic foot -> kilogram per cubic meter: 1.601 846 E+01
        (Unit::LbPerFt3, 1.601846e1, Unit::LbPerFt3.factor() * 1e12),
    ];
    let mut worst = 0.0f64;
    for (u, nist, ours) in table {
        let e = rel(ours, nist);
        eprintln!("units: {:?} ours {:e} NIST {:e} rel {:e}", u, ours, nist, e);
        assert!(e < 5e-7, "{:?}: {} vs NIST {} (rel {:e})", u, ours, nist, e);
        worst = worst.max(e);
    }
    eprintln!("units: NIST worst rel {:e}", worst);
}

/// The exact definitions (NIST SP 811 App. B; the international yard and pound agreement of 1959): 1 lbf = 4.4482216152605
/// N exactly, 1 in = 25.4 mm, 1 lb = 0.45359237 kg; a °F interval is 5/9 K. Each factor equals its closed form to the
/// last bits (measured max rel 4.0e-16, pinned at 2 ulp = 4.5e-16).
#[test]
fn factors_are_the_exact_definitions() {
    let cases: [(Unit, f64); 15] = [
        (Unit::MPa, 1.0),
        (Unit::GPa, 1000.0),
        (Unit::Pa, 1e-6),
        (Unit::Psi, 4.4482216152605 / 645.16),
        (Unit::Ksi, 4448.2216152605 / 645.16),
        (Unit::Msi, 4448221.6152605 / 645.16),
        (Unit::TonnePerMm3, 1.0),
        (Unit::KgPerM3, 1e-12),
        (Unit::GPerCm3, 1e-9),
        (Unit::LbPerIn3, 0.45359237e-3 / 16387.064),
        (Unit::LbPerFt3, 0.45359237e-3 / 28316846.592),
        (Unit::PerDegF, 9.0 / 5.0),
        (Unit::MicroPerK, 1e-6),
        (Unit::WPerMK, 1.0),
        (Unit::JPerKgK, 1.0e6),
    ];
    let mut worst = 0.0f64;
    for (u, want) in cases {
        let e = rel(u.factor(), want);
        worst = worst.max(e);
        assert!(e <= 4.5e-16, "{:?}: {:e} vs {:e} (rel {:e})", u, u.factor(), want, e);
    }
    eprintln!("units: exact-definition worst rel {:e}", worst);
    // Plan §3.1's steel figure: 7850 kg/m^3 = 7.85e-9 t/mm^3.
    assert!(rel(Unit::KgPerM3.to_internal(7850.0), 7.85e-9) <= 4.5e-16);
    // AISC's 6.5e-6 per degF is 11.7e-6 per K.
    assert!(rel(Unit::PerDegF.to_internal(6.5e-6), 11.7e-6) <= 4.5e-16);
    // 1 g/cm^3 = 1000 kg/m^3.
    assert!(rel(Unit::GPerCm3.to_internal(1.0), Unit::KgPerM3.to_internal(1000.0)) <= 4.5e-16);
}

/// Every starting-set figure: published -> internal -> published returns the figure; and every unit on a spread of
/// values. Measured max rel 2.1e-16 over 162 figures (one rounding each way), pinned at 2.3e-16.
#[test]
fn every_builtin_figure_and_every_unit_round_trips() {
    let mut worst = 0.0f64;
    let mut n = 0;
    for m in builtin_materials() {
        for &f in m.model.fields() {
            if let Ok(s) = m.field(f) {
                let back = s.unit().from_internal(s.value());
                let e = rel(back, s.published());
                worst = worst.max(e);
                n += 1;
                assert!(e <= 2.3e-16, "{} {}: {} -> {} (rel {:e})", m.id, f.name(), s.published(), back, e);
            }
        }
    }
    for u in Unit::ALL {
        for v in [1e-9, 3.3e-6, 0.307, 1.0, 7.85, 490.0, 29000.0, 2.1e5, 6.02e8] {
            let back = u.from_internal(u.to_internal(v));
            let e = rel(back, v);
            worst = worst.max(e);
            n += 1;
            assert!(e <= 2.3e-16, "{:?} {}: {} (rel {:e})", u, v, back, e);
        }
    }
    eprintln!("units: round trip {} figures, worst rel {:e}", n, worst);
}

/// A field given in a unit of the wrong kind is refused by name, never converted.
#[test]
fn a_unit_of_the_wrong_kind_is_refused_by_name() {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Typical, "test fixture", Provenance::Recalled).ok();
    let m = Material {
        id: "wrong-unit".into(),
        model: Model::Isotropic(Isotropic { density: s(7850.0, Unit::MPa), ..Isotropic::default() }),
    };
    assert_eq!(m.check(), Err(MaterialError::UnitKind { id: "wrong-unit".into(), field: Field::Density, unit: Unit::MPa }));
    let m = Material {
        id: "wrong-unit2".into(),
        model: Model::Isotropic(Isotropic { poisson: s(0.3, Unit::GPa), ..Isotropic::default() }),
    };
    assert_eq!(m.check(), Err(MaterialError::UnitKind { id: "wrong-unit2".into(), field: Field::Poisson, unit: Unit::GPa }));
}
