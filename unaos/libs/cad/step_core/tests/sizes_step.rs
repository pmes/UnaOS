// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2074, cured by SR2083): a STEP file's lists against the bytes it holds. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use brep_core::Tol;
use sizes_kit::within;
use step_core::{Budget, Over, Refusal};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// The fixture cube with each shell, face and loop list of one entity said `n` times over.
fn cube(n: usize) -> Vec<u8> {
    let s = String::from_utf8(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/cube.step")).unwrap()).unwrap();
    let many = |one: &str| vec![one; n].join(",");
    s.replace("#100,#110,#120,#130,#140,#150", &format!("{},#110,#120,#130,#140,#150", many("#100")))
        .replace("(#101)", &format!("({})", many("#101")))
        .replace("(#103,#104,#105,#106)", &format!("({})", many("#103,#104,#105,#106")))
        .into_bytes()
}

fn read(b: &[u8]) -> bool {
    step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &step_core::Budget::for_host()).is_ok()
}

/// The control: the cube said once is read.
#[test]
fn the_cube_said_once_is_read() {
    within("the_cube_said_once_is_read", 10, 64, || cube(1), |b| assert!(read(b)));
}

#[test]
fn a_list_of_the_same_thing_is_bounded() {
    within("a_list_of_the_same_thing_is_bounded", 10, 256, || cube(2_000), |b| {
        assert_eq!(step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &Budget::for_host()), Err(Refusal::Over(Over::Work)));
    });
}

/// SR2083: a typed parameter in a typed parameter, a hundred thousand deep, where only lists were counted.
#[test]
fn a_type_of_types_does_not_end_the_stack() {
    let make = || {
        let s = String::from_utf8(cube(1)).unwrap();
        let (a, b) = s.split_once("DATA;").unwrap();
        format!("{a}DATA;\n#999999=X({}1{});{b}", "A(".repeat(100_000), ")".repeat(100_000)).into_bytes()
    };
    within("a_type_of_types_does_not_end_the_stack", 10, 256, make, |b| {
        assert!(matches!(step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &Budget::for_host()), Err(Refusal::Syntax { what: "nesting deeper than 64", .. })));
    });
}

/// SR2083: a spline of 200,000 control points followed along its length: each point goes over them all.
#[test]
fn a_long_spline_is_not_followed_by_its_square() {
    let make = || {
        let s = String::from_utf8(cube(1)).unwrap();
        let line = s.lines().find(|l| l.contains("=LINE(") || l.contains("= LINE(")).unwrap().to_string();
        let id = line.split(['=', ' ']).next().unwrap().to_string();
        let point = s.lines().find(|l| l.contains("CARTESIAN_POINT(")).unwrap().split(['=', ' ']).next().unwrap().to_string();
        let n = 200_000;
        let of = |k: usize| vec![format!("#{k}"); 2].join(",");
        let new = [
            format!("{id}=INTERSECTION_CURVE('',#900001,({}),.CURVE_3D.);", of(900_002)),
            format!("#900001=B_SPLINE_CURVE_WITH_KNOTS('',1,({}),.UNSPECIFIED.,.F.,.F.,(2,{}2),({}),.UNSPECIFIED.);", vec![point; n].join(","), "1,".repeat(n - 2), (0..n).map(|k| format!("{k}.")).collect::<Vec<_>>().join(",")),
            "#900002=CYLINDRICAL_SURFACE('',#900003,1.);".to_string(),
            "#900003=AXIS2_PLACEMENT_3D('',#900004,$,$);".to_string(),
            "#900004=CARTESIAN_POINT('',(0.,0.,0.));".to_string(),
        ];
        s.replace(&line, &new.join("\n")).into_bytes()
    };
    within("a_long_spline_is_not_followed_by_its_square", 20, 512, make, |b| {
        assert_eq!(step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &Budget::for_host()), Err(Refusal::Over(Over::Work)));
    });
}

/// SR2083: the limits are asked one by one, and the largest thing a person has is far within them.
#[test]
fn a_document_is_held_to_each_limit() {
    let cube = cube(1);
    let text = std::str::from_utf8(&cube).unwrap();
    let host = Budget::for_host();
    let of = |b: Budget| step_core::read(text, Tol::DEFAULT, &b).map(|b| b.len());
    assert_eq!(of(host), Ok(1));
    assert_eq!(of(Budget { max_faces: 5, ..host }), Err(Refusal::Over(Over::Faces)));
    assert_eq!(of(Budget { max_bytes: 1000, ..host }), Err(Refusal::Over(Over::Bytes)));
    // The bytes of the file itself are room enough for it: 1,024 steps each, and it takes no fifth of them.
    assert_eq!(of(Budget { max_work: 0, ..host }), Ok(1));
}

// ---- SIZEREAD-2: the cure read again by another hand ----

/// SR2112: one curved face whose loop says four edges 150,000 times over, 2.4 MB of text. A visit is counted as 64 bytes; the walk along
/// the loop holds 32 samples an edge, some 2 KB.
#[test]
#[ignore = "red: LEDGER SR2112"]
fn a_curved_faces_walk_is_held_to_the_budget() {
    let make = || {
        let s = String::from_utf8(cube(1)).unwrap();
        let old = s.lines().find(|l| l.starts_with("#107=PLANE(")).unwrap().to_string();
        s.replace(&old, "#107=CYLINDRICAL_SURFACE('',#108,1.);").replace("(#103,#104,#105,#106)", &format!("({})", vec!["#103,#104,#105,#106"; 150_000].join(","))).into_bytes()
    };
    within("a_curved_faces_walk_is_held_to_the_budget", 60, 768, make, |b| {
        // 256 MiB for what is read; the text's own table is a tenth of a gigabyte beside it.
        let room = Budget { max_bytes: 256 << 20, ..Budget::for_host() };
        assert!(step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &room).is_err());
    });
}

/// SR2083, held: lists 64 deep are read and no more, one entity of a million numbers is passed over or refused, and parentheses that
/// never close are an error.
#[test]
fn a_huge_entity_and_deep_lists_are_answered() {
    let with = |x: &str| {
        let s = String::from_utf8(cube(1)).unwrap();
        let (a, b) = s.split_once("DATA;").unwrap();
        format!("{a}DATA;\n{x}{b}").into_bytes()
    };
    let deep = |n: usize| with(&format!("#999999=X({}1{});", "(".repeat(n), ")".repeat(n)));
    assert!(read(&deep(63)));
    within("a_huge_entity_and_deep_lists_are_answered", 60, 512, || with(&format!("#999999=CARTESIAN_POINT('',({}1.));", "1.,".repeat(1_000_000))), |b| {
        assert!(read(b), "nothing names it");
        for x in ["(".repeat(1_000_000), "#999999=X(".to_string() + &"(".repeat(1_000_000), "#999999=X(".to_string() + &"A(".repeat(500_000)] {
            assert!(!read(&with(&x)));
        }
    });
}
