// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATERIAL-HOT (LEDGER SR1913): what is left of a metal's strength when warm: every point of the four tables, straight between them, nothing past them.

use material_core::{Field, Library, Material, MaterialError, Process};

/// (metal, C, share of its strength), the independent copy of the tables; read on the web but for the two steels' 500 and 600 C, recalled.
const TABLES: [(&str, &[(f64, f64)]); 6] = [
    ("steel-s235", &[(20.0, 1.0), (100.0, 1.0), (150.0, 0.9035), (200.0, 0.807), (300.0, 0.613), (400.0, 0.42), (500.0, 0.36), (600.0, 0.18)]),
    ("steel-a36", &[(20.0, 1.0), (100.0, 1.0), (200.0, 0.807), (300.0, 0.613), (400.0, 0.42), (500.0, 0.36), (600.0, 0.18)]),
    ("al-6061-t6", &[(20.0, 1.0), (60.0, 0.975), (100.0, 0.95), (150.0, 0.91), (175.0, 0.85), (200.0, 0.79), (250.0, 0.55), (300.0, 0.31)]),
    ("ss-304", &[(20.0, 1.0), (60.0, 0.91), (100.0, 0.82), (200.0, 0.68), (300.0, 0.64), (400.0, 0.6), (500.0, 0.54)]),
    ("bolt-8-8", &[(20.0, 1.0), (100.0, 0.968), (150.0, 0.952), (200.0, 0.935), (300.0, 0.903), (400.0, 0.775), (500.0, 0.55), (600.0, 0.22)]),
    ("bolt-10-9", &[(20.0, 1.0), (100.0, 0.968), (150.0, 0.952), (200.0, 0.935), (300.0, 0.903), (400.0, 0.775), (500.0, 0.55), (600.0, 0.22)]),
];

fn yields(m: &Material) -> f64 {
    m.design_strength(Process::Solid).unwrap().value
}

#[test]
fn each_table_is_read_at_its_points_between_them_and_not_past_its_end() {
    let lib = Library::builtin();
    for (id, table) in TABLES {
        let m = lib.get(id).unwrap();
        for &(at, k) in table {
            let w = m.at(at);
            assert!((yields(&w) / yields(m) - k).abs() < 1e-12, "{id} at {at}: {}", yields(&w) / yields(m));
            // Only its strengths: it is as stiff, grows and conducts as before.
            for f in [Field::Young, Field::Poisson, Field::Expansion, Field::Density] {
                assert_eq!(w.field(f), m.field(f));
            }
            assert_eq!(w.check(), Ok(()), "{id} at {at}");
            assert_eq!(w.warmed().is_some(), k < 1.0 || at > 100.0);
        }
        let end = table.last().unwrap().0;
        let past = m.at(end + 1.0);
        let e = past.design_strength(Process::Solid).unwrap_err();
        assert!(matches!(&e, MaterialError::Hot { to: Some(t), .. } if *t == end), "{id}: {e}");
        println!("{e}");
    }
}

#[test]
fn a_metal_without_a_table_and_one_colder_than_made() {
    let lib = Library::builtin();
    let brass = lib.get("brass-c360").unwrap();
    assert_eq!(brass.at(100.0), *brass, "80 K over 20 C");
    let e = brass.at(101.0).design_strength(Process::Solid).unwrap_err();
    assert!(matches!(e, MaterialError::Hot { to: None, .. }) && e.to_string().contains("how strong brass-c360 is at 101 C is not known here"), "{e}");
    for m in lib.iter() {
        assert_eq!(m.at(-60.0), *m, "{}", m.id);
        assert_eq!(m.at(20.0), *m, "{}", m.id);
    }
}

#[test]
fn a_swinging_load_has_a_figure_to_100_c_and_none_over() {
    let lib = Library::builtin();
    let al = lib.get("al-6061-t6").unwrap();
    let se = |m: &Material| m.field(Field::Endurance).map(|e| e.value());
    assert!((se(&al.at(100.0)).unwrap() / (0.95 * 96.5) - 1.0).abs() < 1e-12);
    let e = se(&al.at(101.0)).unwrap_err();
    assert!(e.to_string().contains("no figure for how it lasts under a swinging load is given over 100 C"), "{e}");
    assert!(se(&lib.get("steel-s235").unwrap().at(101.0)).is_err());
    // What never had one says so as ever.
    assert!(matches!(se(&lib.get("ss-304").unwrap().at(90.0)), Err(MaterialError::MaterialField { .. })));
}
