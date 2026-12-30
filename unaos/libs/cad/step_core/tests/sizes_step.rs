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

/// SR2112: one curved face whose loop says four edges 150,000 times over, 3 MB of text. A visit is counted as 64 bytes; the walk along
/// the loop holds 32 samples an edge, some kilobytes, and is asked for before it is taken.
#[test]
fn a_curved_faces_walk_is_held_to_the_budget() {
    let make = || {
        let s = String::from_utf8(cube(1)).unwrap();
        let old = s.lines().find(|l| l.starts_with("#107=PLANE(")).unwrap().to_string();
        s.replace(&old, "#107=CYLINDRICAL_SURFACE('',#108,1.);").replace("(#103,#104,#105,#106)", &format!("({})", vec!["#103,#104,#105,#106"; 150_000].join(","))).into_bytes()
    };
    within("a_curved_faces_walk_is_held_to_the_budget", 60, 768, make, |b| {
        // 256 MiB for what is read; the text's own table is a tenth of a gigabyte beside it.
        let room = Budget { max_bytes: 256 << 20, ..Budget::for_host() };
        assert_eq!(step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &room), Err(Refusal::Over(Over::Bytes)));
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

/// `n` rounded plates with a bore, eleven faces each and five of them curved, every one a shape of its own that shares nothing: what CAD programs write.
fn plates(n: usize) -> Vec<u8> {
    use brep_core::sketch_core::{Arc2, Edge, EntityId, Loop, Profile};
    use brep_core::{Frame, Vec2, Vec3, extrude};
    use std::f64::consts::{FRAC_PI_2 as Q, PI, TAU};
    let c = [(6.0, 6.0), (34.0, 6.0), (34.0, 24.0), (6.0, 24.0)];
    let at = |i: usize, t: f64| Vec2::new(c[i % 4].0 + 6.0 * t.cos(), c[i % 4].1 + 6.0 * t.sin());
    let mut edges = Vec::new();
    for i in 0..4 {
        let a = (i as f64 - 2.0) * Q;
        edges.push(Edge::Arc { arc: Arc2 { centre: Vec2::new(c[i].0, c[i].1), radius: 6.0, start: a, sweep: Q }, src: EntityId(2 * i as u32) });
        edges.push(Edge::Line { from: at(i, a + Q), to: at(i + 1, a + Q), src: EntityId(2 * i as u32 + 1) });
    }
    let bore = Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(20.0, 15.0), radius: 3.0, start: 0.0, sweep: -TAU }, src: EntityId(9) }], area: -9.0 * PI };
    let p = Profile { outer: Loop { edges, area: 1200.0 - 144.0 + 36.0 * PI }, holes: vec![bore] };
    let b = extrude(&p, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 5.0, Tol::DEFAULT).unwrap();
    assert_eq!(b.faces.len(), 11); // four rounds, four flats, two ends, the bore
    let h = step_core::Header { name: "m", timestamp: "t", author: "a", organization: "o", originating_system: "s", description: "d" };
    let s = step_core::write(std::slice::from_ref(&b), &h, Tol::DEFAULT).unwrap();
    let (head, rest) = s.split_once("DATA;\n").unwrap();
    let (data, end) = rest.split_once("ENDSEC;").unwrap();
    let step = data.lines().count() * 2 + 10;
    let mut o = format!("{head}DATA;\n");
    for k in 0..n {
        // Every number after a # is moved on.
        for (i, part) in data.split('#').enumerate() {
            if i > 0 {
                let d = part.find(|c: char| !c.is_ascii_digit()).unwrap();
                o += &format!("#{}{}", part[..d].parse::<usize>().unwrap() + k * step, &part[d..]);
            } else {
                o += part;
            }
        }
    }
    (o + "ENDSEC;" + end).into_bytes()
}

/// SR2112: a good file of a million faces is within the desktop's room, asked at a sixteenth of the size with a sixteenth of the room: 65,538 faces, half
/// of them curved. Were the walks added up face by face, it would not be.
#[test]
fn a_file_of_many_faces_is_read() {
    let host = Budget::for_host();
    let room = Budget { max_faces: host.max_faces / 16, max_bytes: host.max_bytes / 16, max_work: host.max_work / 16 };
    within("a_file_of_many_faces_is_read", 300, 6144, || plates(5_958), |b| {
        let r = step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &room).unwrap();
        assert_eq!(r.iter().map(|b| b.faces.len()).sum::<usize>(), 65_538);
    });
}

/// A face of a ball of radius 9 whose one loop of `2 n + 6` co-edges goes up a meridian from pole to pole and down another, the middle of the
/// first gone to and fro `n` times: the loop whose walk holds most, for its two crossings of the axis are tried three ways.
fn lune(n: usize) -> Vec<u8> {
    let s = String::from_utf8(cube(1)).unwrap();
    let plane = s.lines().find(|l| l.starts_with("#107=PLANE(")).unwrap().to_string();
    let mut o = String::from("#107=SPHERICAL_SURFACE('',#9000,9.);\n#9000=AXIS2_PLACEMENT_3D('',#9001,$,$);\n#9001=CARTESIAN_POINT('',(0.,0.,0.));\n");
    let mut refs = Vec::new();
    for (m, u) in [(0, 0.0f64), (1, 1.0)] {
        let base = 9100 + 100 * m;
        // The circle's plane holds the axis: x outward, and up.
        o += &format!("#{base}=CIRCLE('',#{},9.);\n#{}=AXIS2_PLACEMENT_3D('',#9001,#{},#{});\n", base + 1, base + 1, base + 2, base + 3);
        o += &format!("#{}=DIRECTION('',({:?},{:?},0.));\n#{}=DIRECTION('',({:?},{:?},0.));\n", base + 2, u.sin(), -u.cos(), base + 3, u.cos(), u.sin());
        for k in 0..4 {
            let t = (k as f64 / 3.0 - 0.5) * std::f64::consts::PI;
            let (r, z) = (9.0 * t.cos(), 9.0 * t.sin());
            o += &format!("#{}=VERTEX_POINT('',#{});\n#{}=CARTESIAN_POINT('',({:?},{:?},{:?}));\n", base + 10 + k, base + 20 + k, base + 20 + k, r * u.cos(), r * u.sin(), z);
        }
        for k in 0..3 {
            o += &format!("#{}=EDGE_CURVE('',#{},#{},#{base},.T.);\n", base + 30 + k, base + 10 + k, base + 11 + k);
            o += &format!("#{}=ORIENTED_EDGE('',*,*,#{},.T.);\n#{}=ORIENTED_EDGE('',*,*,#{},.F.);\n", base + 40 + k, base + 30 + k, base + 50 + k, base + 30 + k);
        }
        let to_and_fro = if m == 0 { format!("#{},#{},", base + 41, base + 51).repeat(n) } else { String::new() };
        refs.push(if m == 0 { format!("#{},{to_and_fro}#{},#{}", base + 40, base + 41, base + 42) } else { format!("#{},#{},#{}", base + 52, base + 51, base + 50) });
    }
    s.replace(&plane, o.trim_end()).replace("(#103,#104,#105,#106)", &format!("({})", refs.join(","))).into_bytes()
}

/// SR2112: 8,192 bytes a co-edge are asked for a curved face, and its walk and all that is read of it beside are held in that: 33,006 co-edges, just past
/// where the walk's lists have doubled.
#[test]
fn a_walk_holds_no_more_than_is_asked() {
    let n = 16_500;
    within("a_walk_holds_no_more_than_is_asked", 120, ((2 * n + 6) * 8192) >> 20, || lune(n), |b| {
        let r = step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT, &Budget::for_host());
        assert!(!matches!(r, Err(Refusal::Over(_) | Refusal::Syntax { .. })), "{r:?}");
        let said = format!("{r:?}");
        eprintln!("{}", &said[..said.len().min(120)]);
    });
}
