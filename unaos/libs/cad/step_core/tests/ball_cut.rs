// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-BALL-FACE (LEDGER SR1930): a ball face with a cut in it out as STEP and back, and one from a file written here by hand. The slanted edge
//! needs no entity of its own: it is a CIRCLE on a SPHERICAL_SURFACE.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Plane, Quat, SurfaceKind, Tol, Transform, Vec3, area, difference, intersection, tessellate, trim::is_cut, union, validate, volume};
use core::f64::consts::{FRAC_PI_2, PI};
use step_core::{Header, write};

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
/// A ball of radius 26 between the flats z = -20 and 20, turned from its own outline.
fn barrel() -> Brep {
    use brep_core::sketch_core::{Edge, Loop};
    use brep_core::{Arc2, EntityId, Frame, Profile, Vec2, revolve};
    let rho = (676.0f64 - 400.0).sqrt();
    let a = (20.0f64).atan2(rho);
    let line = |p: (f64, f64), q: (f64, f64), n| Edge::Line { from: Vec2::new(p.0, p.1), to: Vec2::new(q.0, q.1), src: EntityId(n) };
    let edges = vec![
        line((0.0, -20.0), (rho, -20.0), 1),
        Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: 26.0, start: -a, sweep: 2.0 * a }, src: EntityId(2) },
        line((rho, 20.0), (0.0, 20.0), 3),
        line((0.0, 20.0), (0.0, -20.0), 4),
    ];
    let f = Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &f, Vec2::ZERO, Vec2::new(0.0, 1.0), 2.0 * PI, T).unwrap()
}
/// The rim of radius `a` where a neck along x leaves the ball, rounded by `r`.
fn rounded(b: &Brep, a: f64, r: f64) -> Brep {
    let on = |c: &Curve| matches!(c, Curve::Circle { f, r } if (r - a).abs() < 1e-9 && (f.o.x - (676.0 - a * a).sqrt()).abs() < 1e-9);
    let e: Vec<_> = b.edges.iter().filter(|e| on(&e.curve)).map(|e| e.id).collect();
    brep_core::fillet(b, &e, r, T).unwrap()
}
fn balls(b: &Brep) -> usize {
    (0..b.faces.len()).filter(|&i| b.faces[i].surface.kind() == SurfaceKind::Sphere && is_cut(b, i as u32)).count()
}

#[test]
fn out_and_back() {
    let bar = |r: f64, l: f64| turned(&at(&cylinder(r, l, T).unwrap(), 0.0, 0.0, 0.0), Vec3::Y, FRAC_PI_2);
    let lean = |b: &Brep| turned(b, Vec3::new(1.0, 0.2, 0.1), 0.3);
    let hole = difference(&barrel(), &lean(&bar(7.0, 60.0)), T).unwrap();
    let flat = at(&box_(60.0, 90.0, 90.0, T).unwrap(), 17.0, -45.0, -45.0);
    let neck = union(&barrel(), &bar(12.0, 50.0), T).unwrap();
    let parts = [
        ("a leaning hole", hole.clone()),
        ("a neck", neck.clone()),
        ("a flat over the hole", difference(&hole, &flat, T).unwrap()),
        ("what the flat takes", intersection(&hole, &flat, T).unwrap()),
        // Its root rounded (ROOT-ON-BALL, SR1932): a torus between the neck and the ball, a circle on each.
        ("a neck with its root rounded", rounded(&neck, 12.0, 2.5)),
        // A whole cap: its box is the slanted circle's own reach, and no sample stands at its highest place.
        ("a cap alone", intersection(&barrel(), &turned(&flat, Vec3::new(0.3, 1.0, -0.5), 0.23), T).unwrap()),
        ("a neck, turned over", turned(&neck, Vec3::new(1.0, 2.0, -0.5), 2.0)),
        ("a hole, mirrored", hole.mirrored(&Plane::from_point_normal(Vec3::ZERO, Vec3::new(0.6, 0.0, 0.8)).unwrap()).unwrap()),
    ];
    for (what, b) in parts {
        assert!(balls(&b) > 0, "{what}");
        let t = text(&b);
        assert!(t.contains("SPHERICAL_SURFACE") && t.contains("CIRCLE") && !t.contains("INTERSECTION_CURVE"), "{what}");
        let back = read(&t, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!((back.vertices.len(), back.edges.len(), back.faces.len(), back.loops.len(), balls(&back)), (b.vertices.len(), b.edges.len(), b.faces.len(), b.loops.len(), balls(&b)), "{what}");
        let off = [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())].map(|(x, y)| ((x - y) / y).abs());
        println!("{what}: volume {:.1e}, area {:.1e}", off[0], off[1]);
        assert!(off.iter().all(|x| *x <= 1e-13), "{what}: {off:?}");
        // The box the face is given holds what the first one's did: the circle's own highest and lowest places, not its samples'.
        let boxes = |b: &Brep| b.faces.iter().filter(|f| f.surface.kind() == SurfaceKind::Sphere).filter_map(|f| f.uv).fold((f64::INFINITY, f64::NEG_INFINITY), |m, u| (m.0.min(u.v0), m.1.max(u.v1)));
        let (p, q) = (boxes(&back), boxes(&b));
        assert!((p.0 - q.0).abs() <= 1e-12 && (p.1 - q.1).abs() <= 1e-12, "{what}: {p:?} {q:?}");
        let m = tessellate(&back, 0.1, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert!(m.mesh.boundary_loops().unwrap().is_empty(), "{what}");
    }
}

/// Written by hand, not by our writer: half a cap of a ball of radius 10, x from 6 and y from 0. Three faces, three edges, two corners; the ball's axis leans
/// (0, 0.6, 0.8), so neither circle is about it or through its poles; both circles run against their edges, and the entities stand in no order.
const BY_HAND: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('half a cap'),'2;1');
FILE_NAME('cap.stp','2026-12-24T00:00:00',('hand'),('none'),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#900=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#800),#990);
#800=MANIFOLD_SOLID_BREP('half cap',#700);
#700=CLOSED_SHELL('',(#603,#601,#602));
#601=ADVANCED_FACE('ball',(#511),#401,.T.);
#602=ADVANCED_FACE('x = 6',(#512),#402,.F.);
#603=ADVANCED_FACE('y = 0',(#513),#403,.F.);
#511=FACE_OUTER_BOUND('',#521,.T.);
#512=FACE_OUTER_BOUND('',#522,.T.);
#513=FACE_OUTER_BOUND('',#523,.T.);
#521=EDGE_LOOP('',(#531,#532));
#522=EDGE_LOOP('',(#533,#534));
#523=EDGE_LOOP('',(#535,#536));
#531=ORIENTED_EDGE('',*,*,#301,.F.);
#532=ORIENTED_EDGE('',*,*,#302,.F.);
#533=ORIENTED_EDGE('',*,*,#302,.T.);
#534=ORIENTED_EDGE('',*,*,#303,.T.);
#535=ORIENTED_EDGE('',*,*,#301,.T.);
#536=ORIENTED_EDGE('',*,*,#303,.F.);
/* in the flat y = 0, from the low corner by x = 10 to the high one: the circle's own way is the other */
#301=EDGE_CURVE('',#201,#202,#251,.F.);
/* round the flat x = 6 on the side y > 0, from the high corner to the low one */
#302=EDGE_CURVE('',#202,#201,#252,.F.);
#303=EDGE_CURVE('',#201,#202,#253,.T.);
#251=CIRCLE('',#151,10.);
#252=CIRCLE('',#152,8.);
#253=LINE('',#101,#163);
#163=VECTOR('',#113,1.);
#201=VERTEX_POINT('low',#101);
#202=VERTEX_POINT('high',#102);
#401=SPHERICAL_SURFACE('',#141,10.);
#402=PLANE('',#142);
#403=PLANE('',#143);
#141=AXIS2_PLACEMENT_3D('',#100,#114,#111);
#142=AXIS2_PLACEMENT_3D('',#103,#111,#112);
#143=AXIS2_PLACEMENT_3D('',#100,#112,#113);
#151=AXIS2_PLACEMENT_3D('',#100,#112,#111);
#152=AXIS2_PLACEMENT_3D('',#103,#111,#112);
#100=CARTESIAN_POINT('',(0.,0.,0.));
#101=CARTESIAN_POINT('',(6.,0.,-8.));
#102=CARTESIAN_POINT('',(6.,0.,8.));
#103=CARTESIAN_POINT('',(6.,0.,0.));
#111=DIRECTION('',(1.,0.,0.));
#112=DIRECTION('',(0.,1.,0.));
#113=DIRECTION('',(0.,0.,1.));
#114=DIRECTION('',(0.,0.6,0.8));
#990=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#994))GLOBAL_UNIT_ASSIGNED_CONTEXT((#991,#992,#993))REPRESENTATION_CONTEXT('',''));
#991=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));
#992=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));
#993=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());
#994=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#991,'','');
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn a_file_written_by_hand() {
    let b = read(BY_HAND, T).unwrap_or_else(|e| panic!("{e:?}")).remove(0);
    validate(&b, T).unwrap();
    assert_eq!(balls(&b), 1);
    // Half a cap 4 high: pi h^2 (3 R - h) / 6; its skin pi R h; half a disc of 8; a bow of the great circle.
    let (h, r) = (4.0, 10.0f64);
    let want = PI * h * h * (3.0 * r - h) / 6.0;
    let bow = r * r * (0.6f64).acos() - 6.0 * 8.0;
    let skin = PI * r * h + PI * 32.0 + bow;
    assert!((volume(&b).unwrap() / want - 1.0).abs() <= 1e-13, "{} against {want}", volume(&b).unwrap());
    assert!((area(&b).unwrap() / skin - 1.0).abs() <= 1e-13, "{} against {skin}", area(&b).unwrap());
    assert_eq!(b.edges.iter().filter(|e| matches!(e.curve, Curve::Circle { .. })).count(), 2);
    assert!(tessellate(&b, 0.05, T).unwrap().mesh.boundary_loops().unwrap().is_empty());
}

/// The same ball with its axis through the face: refused by name, not misread.
#[test]
fn a_face_that_holds_its_pole_is_refused() {
    let t = BY_HAND.replace("(0.,0.6,0.8)", "(0.8,0.6,0.)").replace("#141=AXIS2_PLACEMENT_3D('',#100,#114,#111);", "#141=AXIS2_PLACEMENT_3D('',#100,#114,#113);");
    let got = read(&t, T).map(|b| volume(&b[0]));
    println!("{got:?}");
    assert!(matches!(&got, Err(step_core::Refusal::Unsupported { entity, instance: 601 }) if entity.starts_with("ADVANCED_FACE")), "{got:?}");
}
