// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BALL-FACE-POLE (LEDGER SR1933): a cut ball face that holds a point the ball was turned about, out as STEP and back. We write it by one edge loop through
//! that point, along the seam to it and back, with no VERTEX_LOOP. The forms another program writes are refused by the face's name.

use brep_core::primitives::{box_, cylinder, sphere};
use brep_core::{Brep, Plane, Quat, SurfaceKind, Tol, Transform, Vec3, area, difference, tessellate, trim::is_cut, validate, volume};
use step_core::{Header, Refusal, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn at(b: &Brep, x: f64, y: f64, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap()
}
fn turned(b: &Brep, axis: Vec3, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(axis, a).unwrap()).unwrap()).unwrap()
}
fn text(b: &Brep) -> String {
    let hdr = Header { name: "part", timestamp: "2026-12-24T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    write(core::slice::from_ref(b), &hdr, T).unwrap()
}
fn balls(b: &Brep) -> usize {
    (0..b.faces.len()).filter(|&i| b.faces[i].surface.kind() == SurfaceKind::Sphere && is_cut(b, i as u32)).count()
}
/// Half a ball of 26 on the flat z = 0.
fn dome() -> Brep {
    difference(&sphere(26.0, T).unwrap(), &at(&box_(80.0, 80.0, 40.0, T).unwrap(), -40.0, -40.0, -40.0), T).unwrap()
}

#[test]
fn out_and_back() {
    let rod = |r: f64, x: f64, y: f64| at(&cylinder(r, 80.0, T).unwrap(), x, y, -40.0);
    let ball = sphere(26.0, T).unwrap();
    let across = difference(&ball, &turned(&rod(7.0, 0.0, 0.0), Vec3::new(1.0, 0.3, 0.0), 1.2), T).unwrap();
    let scallop = difference(&dome(), &rod(8.0, 20.0, 15.0), T).unwrap();
    let flat = at(&box_(60.0, 90.0, 90.0, T).unwrap(), 0.0, -45.0, -45.0);
    let parts = [
        ("a whole ball with a hole across", across.clone(), 0),
        ("half a ball", dome(), 0),
        ("half a ball with a scallop", scallop.clone(), 1),
        ("a hole beside its middle", difference(&dome(), &rod(4.0, -6.0, 8.0), T).unwrap(), 1),
        ("a scallop that takes the pole", difference(&dome(), &rod(9.0, 4.0, 4.0), T).unwrap(), 1),
        ("a ball halved through both poles", difference(&ball, &turned(&flat, Vec3::Z, 0.6), T).unwrap(), 0),
        ("the scallop, turned over", turned(&scallop, Vec3::new(1.0, 2.0, -0.5), 2.0), 1),
        ("the hole across, mirrored", across.mirrored(&Plane::from_point_normal(Vec3::ZERO, Vec3::new(0.6, 0.0, 0.8)).unwrap()).unwrap(), 0),
    ];
    for (what, b, curves) in parts {
        let t = text(&b);
        assert!(t.contains("SPHERICAL_SURFACE") && !t.contains("VERTEX_LOOP"), "{what}");
        // The scallop's edge by the name of what it is, between the ball and the round; each edge once or in the seam's pieces.
        assert_eq!(t.matches("section of a ball and a cylinder").count() >= curves, true, "{what}");
        assert!(!t.contains("section of a torus") && !t.contains("TOROIDAL"), "{what}");
        let back = read(&t, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!((back.vertices.len(), back.edges.len(), back.faces.len(), back.loops.len(), balls(&back)), (b.vertices.len(), b.edges.len(), b.faces.len(), b.loops.len(), balls(&b)), "{what}");
        let off = [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())].map(|(x, y)| ((x - y) / y).abs());
        println!("{what}: volume {:.1e}, area {:.1e}, cut balls {}", off[0], off[1], balls(&b));
        assert!(off.iter().all(|x| *x <= 1e-12), "{what}: {off:?}");
        let m = tessellate(&back, 0.1, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert!(m.mesh.boundary_loops().unwrap().is_empty(), "{what}");
    }
}

/// Written by hand: the cap of a ball of 10 above z = 6, its edge one circle of 8. `bounds` are the ball face's, `axis` the ball's own.
fn cap(bounds: &str, axis: &str) -> String {
    format!(
        "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('a cap'),'2;1');
FILE_NAME('cap.stp','2026-12-24T00:00:00',('hand'),('none'),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#900=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#800),#990);
#800=MANIFOLD_SOLID_BREP('cap',#700);
#700=CLOSED_SHELL('',(#601,#602));
#601=ADVANCED_FACE('ball',({bounds}),#401,.T.);
#602=ADVANCED_FACE('z = 6',(#512),#402,.F.);
#511=FACE_OUTER_BOUND('',#521,.T.);
#512=FACE_OUTER_BOUND('',#522,.T.);
#513=FACE_BOUND('',#523,.T.);
#521=EDGE_LOOP('',(#531));
#522=EDGE_LOOP('',(#532));
#523=VERTEX_LOOP('',#202);
#531=ORIENTED_EDGE('',*,*,#301,.T.);
#532=ORIENTED_EDGE('',*,*,#301,.F.);
#301=EDGE_CURVE('',#201,#201,#251,.T.);
#251=CIRCLE('',#151,8.);
#201=VERTEX_POINT('',#101);
#202=VERTEX_POINT('',#102);
#401=SPHERICAL_SURFACE('',#141,10.);
#402=PLANE('',#151);
#141=AXIS2_PLACEMENT_3D('',#100,#{axis},#112);
#151=AXIS2_PLACEMENT_3D('',#103,#113,#111);
#100=CARTESIAN_POINT('',(0.,0.,0.));
#101=CARTESIAN_POINT('',(8.,0.,6.));
#102=CARTESIAN_POINT('',(0.,0.,10.));
#103=CARTESIAN_POINT('',(0.,0.,6.));
#111=DIRECTION('',(1.,0.,0.));
#112=DIRECTION('',(0.,1.,0.));
#113=DIRECTION('',(0.,0.,1.));
#114=DIRECTION('',(0.28,0.,0.96));
#990=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#994))GLOBAL_UNIT_ASSIGNED_CONTEXT((#991,#992,#993))REPRESENTATION_CONTEXT('',''));
#991=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));
#992=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));
#993=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());
#994=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#991,'','');
ENDSEC;
END-ISO-10303-21;
"
    )
}

#[test]
fn the_forms_of_other_programs() {
    // The ball's axis square to the cap's: no pole on the face, and it reads, to pi h^2 (3 R - h) / 3.
    let b = read(&cap("#511", "111"), T).unwrap_or_else(|e| panic!("{e:?}")).remove(0);
    let want = core::f64::consts::PI * 16.0 * 26.0 / 3.0;
    assert!((volume(&b).unwrap() / want - 1.0).abs() < 1e-13);
    for (what, bounds, axis) in [
        ("the pole a VERTEX_LOOP of its own, the edge about the axis", "#511,#513", "113"),
        ("the same, the edge slanting", "#511,#513", "114"),
        ("no word of the pole, the edge about the axis", "#511", "113"),
        ("no word of the pole, the edge slanting", "#511", "114"),
    ] {
        let got = read(&cap(bounds, axis), T).map(|b| volume(&b[0]));
        println!("{what}: {got:?}");
        assert!(matches!(&got, Err(Refusal::Unsupported { .. })), "{what}: {got:?}");
    }
}
