// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGMATERIALS (LEDGER SR1323): the design strength (plan §3.1) — bulk metals at their yield, a printed part at its
//! weakest known strength with the `printed:` line saying what was assumed, infill below solid refused by name.

use material_core::{
    Basis, Field, Isotropic, Library, Material, MaterialError, Model, Process, Provenance, Sourced, StrengthNote,
    Transverse, Unit,
};

fn s(v: f64) -> Option<Sourced> {
    Sourced::new(v, Unit::MPa, Basis::Measured, "test fixture", Provenance::Recalled).ok()
}

fn printed(xy: Option<f64>, z: Option<f64>) -> Material {
    Material {
        id: "coupon-fixture".into(),
        model: Model::Transverse(Transverse { ultimate_xy: xy.and_then(s), ultimate_z: z.and_then(s), ..Transverse::default() }),
    }
}

const SOLID: Process = Process::Printed { infill: 1.0 };

#[test]
fn bulk_metals_use_their_yield() {
    let lib = Library::builtin();
    let st = lib.get("steel-s235").unwrap().design_strength(Process::Solid).unwrap();
    assert_eq!((st.value, st.field, st.basis, st.note, st.recalled), (235.0, Field::Yield, Basis::Minimum, StrengthNote::Bulk, true));
    assert_eq!(st.note.line(), None);
    let al = lib.get("al-6061-t6").unwrap().design_strength(Process::Solid).unwrap();
    assert_eq!((al.value, al.basis), (276.0, Basis::Typical));
    // ASTM A36's 36 ksi in MPa: 36 x 6.894757293168 = 248.2112625540 (NIST SP 811 exact psi).
    let a36 = lib.get("steel-a36").unwrap().design_strength(Process::Solid).unwrap();
    assert!((a36.value - 248.211262554).abs() < 1e-9, "{}", a36.value);
    // MATERIAL-BOLTS (SR1912): brass had none; its rod's least yield now.
    let brass = lib.get("brass-c360").unwrap().design_strength(Process::Solid).unwrap();
    assert_eq!((brass.value, brass.field, brass.basis), (170.0, Field::Yield, Basis::Minimum));
    // No sourced strength: refused by name, never a guess.
    assert_eq!(
        lib.get("pa6").unwrap().design_strength(SOLID),
        Err(MaterialError::MaterialField { id: "pa6".into(), field: Field::Ultimate })
    );
    // A brittle entry (ultimate only) uses its ultimate.
    let brittle = Material { id: "brittle".into(), model: Model::Isotropic(Isotropic { ultimate: s(120.0), ..Isotropic::default() }) };
    assert_eq!(brittle.design_strength(Process::Solid).unwrap().field, Field::Ultimate);
}

#[test]
fn infill_below_solid_is_refused_by_name() {
    let pla = Library::builtin().get("pla").unwrap().clone();
    assert_eq!(pla.design_strength(Process::Printed { infill: 0.2 }), Err(MaterialError::InfillBelowSolid { density: 0.2 }));
    for bad in [0.0, -0.1, 1.5] {
        assert_eq!(pla.design_strength(Process::Printed { infill: bad }), Err(MaterialError::InfillOutOfRange { density: bad }));
    }
    assert!(matches!(
        pla.design_strength(Process::Printed { infill: f64::NAN }),
        Err(MaterialError::InfillOutOfRange { .. })
    ));
    assert_eq!(pla.design_strength(SOLID), Err(MaterialError::MaterialField { id: "pla".into(), field: Field::Ultimate }));
}

#[test]
fn a_printed_part_uses_its_weakest_known_strength_and_says_so() {
    // A filament (isotropic) entry printed: no interlayer data, the factor of safety is an upper bound.
    let fil = Material { id: "filament-fixture".into(), model: Model::Isotropic(Isotropic { ultimate: s(40.0), ..Isotropic::default() }) };
    let st = fil.design_strength(SOLID).unwrap();
    assert_eq!((st.value, st.note), (40.0, StrengthNote::NoInterlayer));
    assert_eq!(st.note.line().unwrap(), "printed: no interlayer data, factor of safety is an upper bound");

    // Coupon data with an across-layer strength below the in-plane one: the across-layer strength is used.
    let st = printed(Some(50.0), Some(30.0)).design_strength(SOLID).unwrap();
    assert_eq!((st.value, st.field, st.note), (30.0, Field::UltimateZ, StrengthNote::AcrossLayer(30.0)));
    assert_eq!(st.note.line().unwrap(), "printed: across-layer strength assumed = 30 MPa");

    // In-plane weaker than across (unusual, still the weakest wins).
    let st = printed(Some(50.0), Some(60.0)).design_strength(Process::Solid).unwrap();
    assert_eq!((st.value, st.field, st.note), (50.0, Field::UltimateXy, StrengthNote::AcrossLayer(60.0)));

    // In-plane only: an upper bound.
    let st = printed(Some(50.0), None).design_strength(SOLID).unwrap();
    assert_eq!((st.value, st.note), (50.0, StrengthNote::NoInterlayer));

    // Across only.
    let st = printed(None, Some(25.0)).design_strength(SOLID).unwrap();
    assert_eq!((st.value, st.note), (25.0, StrengthNote::AcrossLayer(25.0)));

    // Neither: refused by name.
    assert_eq!(
        printed(None, None).design_strength(SOLID),
        Err(MaterialError::MaterialField { id: "coupon-fixture".into(), field: Field::UltimateXy })
    );
}
