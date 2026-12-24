//! VUGMERGEEDGE (LEDGER SR1348): a boolean's result has no topology the shape does not need. Step 6c of src/bool.rs
//! merges two faces of the two operands that lie on one surface across the edges they share (B), and the two edges of
//! one line or circle that meet at a vertex only their two faces share (A), to a fixed point. Every number below is a
//! closed form named beside it (box V = l w h, A = 2 (lw + lh + wh); cylinder V = pi r^2 h, lateral area 2 pi r h; an r
//! fillet of a convex right-angle edge of length L removes (4 - pi) r^2 L / 4, i.e. (4 - pi) L at r = 2). The relative
//! error each meets was MEASURED on the first run (printed by `check`) and is pinned in PIN.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{
    Arc2, Brep, Curve, EntityId, Frame, NameRefusal, Op, Profile, Ref, RefKind, Refusal, Regularised, Source, Surface,
    Tol, Vec2, Vec3, combine, difference, extrude, fillet, properties, tessellate, union, validate,
};
use brep_core::primitives::{box_, cylinder};
use common::{manifold_chi, mesh_volume};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const CHORD: f64 = 0.05;
// The worst relative volume / area error over every closed form in this file, measured on the first run: see the
// `check` lines: volume 2.42e-15 and area 4.90e-15, both on the stacked cylinders; the repro's fillet 1.5e-16. Pinned:
const PIN: f64 = 1e-14;

fn lines(pts: &[(f64, f64)]) -> PLoop {
    let n = pts.len();
    let mut area = 0.0;
    let edges = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            area += (a.0 * b.1 - b.0 * a.1) / 2.0;
            PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i as u32) }
        })
        .collect();
    PLoop { edges, area }
}

fn at_z(z: f64) -> Frame {
    Frame::WORLD.moved(Vec3::new(0.0, 0.0, z))
}

fn prism(pts: &[(f64, f64)], z0: f64, z1: f64) -> Brep {
    extrude(&Profile { outer: lines(pts), holes: Vec::new() }, &at_z(z0), Vec3::Z, z1 - z0, T).unwrap()
}

fn bx(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Brep {
    prism(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], z0, z1)
}

fn cyl(cx: f64, cy: f64, z0: f64, r: f64, h: f64, dir: f64, start: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep: TAU };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(7) }], area: PI * r * r }, holes: Vec::new() };
    extrude(&p, &at_z(z0), Vec3::Z * dir, h, T).unwrap()
}

fn rel(a: f64, b: f64) -> f64 {
    if b == 0.0 { a.abs() } else { ((a - b) / b).abs() }
}

/// (vertices, edges, faces).
fn counts(b: &Brep) -> (usize, usize, usize) {
    (b.vertices.len(), b.edges.len(), b.faces.len())
}

/// Validate; volume and area to their closed forms within PIN; vertex / edge / face counts; the tessellation through
/// mesh_core's own road: the mesh validates (mesh_core `Mesh::validate`), is closed and edge-manifold with chi = 2 - 2g
/// per shell, its divergence volume (mesh_core `Mesh::volume`) within chord x area of the exact one, and it converts to
/// the f32 buffers a face draws (`to_f32_buffers`, one f32 triple per vertex).
fn check(what: &str, r: &Brep, volume: f64, area: f64, vef: (usize, usize, usize)) {
    let rep = validate(r, T).unwrap_or_else(|e| panic!("{what}: validate {e:?}"));
    let m = properties(r, T).expect("mass");
    let (ev, ea) = (rel(m.volume, volume), rel(m.area, area));
    println!("{what}: volume {} rel {ev:e}, area {} rel {ea:e}, V E F {:?}", m.volume, m.area, counts(r));
    assert!(ev <= PIN && ea <= PIN, "{what}: volume {} area {} vs {volume} {area}", m.volume, m.area);
    assert_eq!(counts(r), vef, "{what}: vertices, edges, faces");
    let t = tessellate(r, CHORD, T).expect("tessellate");
    t.mesh.validate(T).unwrap_or_else(|e| panic!("{what}: mesh {e:?}"));
    let chi: i64 = rep.genus.iter().map(|g| 2 - 2 * g).sum();
    assert_eq!(manifold_chi(&t.mesh).expect("watertight"), chi, "{what}: mesh chi");
    let mv = t.mesh.volume(T).expect("mesh volume");
    assert!((mv - volume).abs() <= CHORD * area, "{what}: mesh volume {mv} vs {volume}");
    assert!((mesh_volume(&t.mesh) - mv).abs() <= 1e-9 * volume.abs(), "{what}: the two divergence sums agree");
    let buf = t.mesh.to_f32_buffers(T);
    assert_eq!(buf.positions.len(), buf.normals.len(), "{what}: f32 buffers");
    assert!(!buf.positions.is_empty(), "{what}: something to draw");
}

/// The face slot whose plane is z = `z` with its outward normal along +z (`up`) or -z.
fn plane_at(b: &Brep, z: f64, up: bool) -> usize {
    let hits: Vec<usize> = (0..b.faces.len())
        .filter(|&i| {
            let f = &b.faces[i];
            matches!(f.surface, Surface::Plane { f: fr } if (fr.o.z - z).abs() < 1e-9
                && fr.z.z.abs() > 0.5 && ((fr.z.z > 0.0) != f.reversed) == up)
        })
        .collect();
    assert_eq!(hits.len(), 1, "one face at z = {z} ({up})");
    hits[0]
}

/// Every face, edge and vertex: its reference mints and resolves back to it (a merged face minting its PRIMARY source,
/// `src`), or it refuses `Ambiguous` by name (a face a boolean split into pieces carrying one source, SR1331).
/// Returns how many refused.
fn round_trip(what: &str, b: &Brep) -> usize {
    let mut amb = 0;
    for f in 0..b.faces.len() as u32 {
        match b.face_ref(f) {
            Ok(r) => {
                assert_eq!(b.resolve_face(&r), Ok(f), "{what}: face {f}");
                if let Ref::Face(s) = &r {
                    assert_eq!(*s, b.faces[f as usize].src, "{what}: face {f} mints its primary source");
                }
            }
            Err(NameRefusal::Ambiguous { .. }) => amb += 1,
            Err(e) => panic!("{what}: face {f}: {e:?}"),
        }
        if !b.faces[f as usize].also.is_empty() {
            assert!(b.face_ref(f).is_ok(), "{what}: a merged face mints");
        }
    }
    for e in 0..b.edges.len() as u32 {
        match b.edge_ref(e) {
            Ok(r) => assert_eq!(b.resolve_edge(&r), Ok(e), "{what}: edge {e}"),
            Err(NameRefusal::Ambiguous { .. }) => amb += 1,
            Err(x) => panic!("{what}: edge {e}: {x:?}"),
        }
    }
    for v in 0..b.vertices.len() as u32 {
        match b.vertex_ref(v) {
            Ok(r) => assert_eq!(b.resolve_vertex(&r), Ok(v), "{what}: vertex {v}"),
            Err(NameRefusal::Ambiguous { .. }) => amb += 1,
            Err(x) => panic!("{what}: vertex {v}: {x:?}"),
        }
    }
    amb
}

/// combine() with its 6c count printed (the evidence's passes and merges per fixture).
fn run(what: &str, a: &Brep, b: &Brep, op: Op) -> (Brep, Regularised) {
    let (r, st) = combine(a, b, op, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    println!("6c {what}: passes {} face merges {} edge merges {}", st.passes, st.faces, st.edges);
    (r, st)
}

// --- (1) the repro ---------------------------------------------------------------------------------------------------

#[test]
fn a_pad_joined_with_its_own_sketch_is_the_pad_and_its_edge_rounds() {
    // SR1344's repro at the brep level: the 40 x 30 pad, length 10, and the same profile extruded 5, united. Before
    // SR1348 the union kept B's four corners on A's vertical edges (16 edges, 12 vertices: measured at c83fa0188) and
    // the edge at (40, 0) was two edges. Now: the pad, 8 vertices, 12 edges, 6 faces, V 12000, A 2 (1200 + 400 + 300).
    let a = bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0);
    let (r, st) = run("pad joined with its own sketch", &a, &bx(0.0, 0.0, 0.0, 40.0, 30.0, 5.0), Op::Union);
    assert_eq!((st.faces, st.edges), (0, 4), "the four vertical edges re-merged");
    check("pad joined", &r, 12000.0, 3800.0, (8, 12, 6));
    assert!(r.vertices.iter().all(|v| (v.p - Vec3::new(40.0, 0.0, 5.0)).mag() > 1e-9), "no vertex at (40, 0, 5)");
    let e = (0..r.edges.len())
        .find(|&i| {
            let ed = &r.edges[i];
            let (p, q) = (r.vertices[ed.v[0] as usize].p, r.vertices[ed.v[1] as usize].p);
            (p.x - 40.0).abs() < 1e-9 && p.y.abs() < 1e-9 && (q.x - 40.0).abs() < 1e-9 && q.y.abs() < 1e-9
        })
        .expect("the edge at (40, 0)");
    let word = r.edge_ref(e as u32).expect("mints");
    assert!(matches!(&word, Ref::Edge(k) if k.ends.is_none()), "named by its two faces alone: {word:?}");
    assert_eq!(r.resolve_edge(&word), Ok(e as u32));
    // The index form (what a face's edge tool records while it still writes index words): the merged edge keeps the
    // pad's sweep Name `[extrude sweep 0 1]` (profile vertex 1, (40, 0)), and it names ONE edge (two at c83fa0188).
    let sweep = brep_core::Name { op: brep_core::OpKind::Extrude, role: brep_core::Role::Sweep, a: 0, b: 1 };
    assert_eq!(r.edges[e].name, sweep);
    assert_eq!(r.edges_named(sweep).collect::<Vec<_>>(), vec![e as u32]);
    assert_eq!(r.resolve_edge(&Ref::Name(sweep)), Ok(e as u32));
    // The r 2 fillet of the whole edge: 12000 - (4 - pi) 10.
    let f = fillet(&r, &[r.edges[e].id], 2.0, T).expect("fillet");
    let v = properties(&f, T).unwrap().volume;
    println!("pad joined, fillet r 2: V {v} rel {:e}", rel(v, 12000.0 - (4.0 - PI) * 10.0));
    assert!(rel(v, 12000.0 - (4.0 - PI) * 10.0) <= PIN);
    // The cylinder version: the pad r 5, length 10, joined with its own circle extruded 5: the seam re-merged.
    let c = cyl(0.0, 0.0, 0.0, 5.0, 10.0, 1.0, 0.0);
    let (rc, _) = run("cylinder pad joined with its own circle", &c, &cyl(0.0, 0.0, 0.0, 5.0, 5.0, 1.0, 0.0), Op::Union);
    check("cylinder pad joined", &rc, 250.0 * PI, 2.0 * 25.0 * PI + 100.0 * PI, (2, 3, 3));
    let seam = rc.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. })).expect("the seam");
    assert_eq!((seam.t0, seam.t1), (0.0, 10.0), "one seam, z 0..10");
    assert_eq!(round_trip("pad joined", &r) + round_trip("cylinder pad joined", &rc), 0);
}

// --- (2) walls -------------------------------------------------------------------------------------------------------

#[test]
fn boxes_sharing_a_wall_are_the_shapes_a_person_counts() {
    // Full wall: the 2 x 1 x 1 box (8, 12, 6), V 2, A 10. Partial wall: the prism of the octagon (0,0) (2,0) (2,1)
    // (4,1) (4,3) (2,3) (2,2) (0,2), 16 vertices, 24 edges, 10 faces, V 16, A 44. L: the L prism, (12, 18, 8), V 3,
    // A 14. Before SR1348: 10, 12 and 11 faces.
    let fixtures = [
        ("full wall", bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), 2.0, 10.0, (8, 12, 6)),
        ("partial wall", bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), bx(2.0, 1.0, 0.0, 4.0, 3.0, 2.0), 16.0, 44.0, (16, 24, 10)),
        ("L", bx(0.0, 0.0, 0.0, 2.0, 1.0, 1.0), bx(0.0, 1.0, 0.0, 1.0, 2.0, 1.0), 3.0, 14.0, (12, 18, 8)),
    ];
    for (what, a, b, v, area, vef) in fixtures {
        let (r, _) = run(what, &a, &b, Op::Union);
        check(what, &r, v, area, vef);
        assert_eq!(round_trip(what, &r), 0, "{what}: every entity mints and resolves");
        let (ba, _) = run(what, &b, &a, Op::Union);
        assert_eq!(counts(&ba), vef, "{what}: B u A");
    }
}

// --- (3) coaxial cylinders -------------------------------------------------------------------------------------------

#[test]
fn stacked_coaxial_cylinders_are_one_cylinder_where_the_seams_allow() {
    // r 2, heights 3 and 4, seams on one generator: the cylinder of height 7, V 28 pi, A 2 pi 2 7 + 2 pi 4: 3 faces,
    // 3 edges (two circles, one seam z 0..7), 2 vertices.
    let lo = cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0);
    let (r, st) = run("stacked", &lo, &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 0.0), Op::Union);
    assert_eq!((st.faces, st.edges), (1, 1));
    check("stacked", &r, 28.0 * PI, 36.0 * PI, (2, 3, 3));
    let seam = r.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. })).unwrap();
    assert!((seam.t1 - seam.t0 - 7.0).abs() <= 1e-12, "one seam edge of length 7");
    // Overlapping z 0..10 and 5..15: A's side (kept whole by 6b) and B's upper part, one face: 3 faces, V 60 pi.
    let (u, _) = run("coaxial overlap", &cyl(0.0, 0.0, 0.0, 2.0, 10.0, 1.0, 0.0), &cyl(0.0, 0.0, 5.0, 2.0, 10.0, 1.0, 0.0), Op::Union);
    check("coaxial overlap", &u, 60.0 * PI, 68.0 * PI, (2, 3, 3));
    assert_eq!(round_trip("stacked", &r) + round_trip("coaxial overlap", &u), 0);
}

// --- (4) a flush boss keeps its real edges ---------------------------------------------------------------------------

#[test]
fn a_flush_boss_keeps_its_rim() {
    // Nothing the shape needs is merged: the boss's foot on the plate top is a real edge (its faces are not on one
    // surface). Box boss 10 x 8 x 5: V 12400, 11 faces, the 4 rim lines between the plate top and the boss sides;
    // cylinder boss r 5 h 6: V 12000 + 150 pi, 8 faces, the rim circle between the plate top and the boss side.
    let plate = bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0);
    let (r, st) = run("box boss", &plate, &bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0), Op::Union);
    assert_eq!((st.passes, st.faces, st.edges), (1, 0, 0), "nothing to merge");
    assert_eq!(counts(&r).2, 11);
    let top = plate_top(&r);
    let boss_side = |b: &Brep, f: u32| matches!(b.faces[f as usize].src, Source::Operand { k: 1, .. });
    let rim = (0..r.edges.len() as u32).filter(|&e| {
        let u = uses(&r, e);
        u.contains(&top) && u.iter().any(|&f| boss_side(&r, f))
    });
    assert_eq!(rim.count(), 4, "the boss's four foot edges");
    let (c, _) = run("cylinder boss", &plate, &cyl(20.0, 15.0, 10.0, 5.0, 6.0, 1.0, 0.0), Op::Union);
    assert_eq!(counts(&c).2, 8);
    let top = plate_top(&c);
    let rim: Vec<u32> = (0..c.edges.len() as u32)
        .filter(|&e| { let u = uses(&c, e); u.contains(&top) && u.iter().any(|&f| boss_side(&c, f)) })
        .collect();
    assert_eq!(rim.len(), 1, "the rim");
    assert!(matches!(c.edges[rim[0] as usize].curve, Curve::Circle { .. }), "a circle");
}

fn plate_top(b: &Brep) -> u32 {
    plane_at(b, 10.0, true) as u32
}

/// The faces using edge `e`.
fn uses(b: &Brep, e: u32) -> Vec<u32> {
    b.coedges.iter().filter(|c| c.edge == e).map(|c| b.loops[c.loop_ as usize].face).collect()
}

// --- (5) a hole through a merged face ---------------------------------------------------------------------------------

#[test]
fn a_hole_through_a_merged_face_stays_one_inner_loop_and_meshes() {
    // Two 20 x 30 x 10 plates side by side (x 0..20, 20..40) and an r 5 through hole at (10, 15): V = 12000 - 250 pi,
    // A = 2 (1200 - 25 pi) + 2 (40 + 30) 10 + 2 pi 5 10; 7 faces, the top and the bottom one inner loop each.
    let (v, area) = (12000.0 - 250.0 * PI, 2.0 * (1200.0 - 25.0 * PI) + 1400.0 + 100.0 * PI);
    let (left, right) = (bx(0.0, 0.0, 0.0, 20.0, 30.0, 10.0), bx(20.0, 0.0, 0.0, 40.0, 30.0, 10.0));
    let cutter = cyl(10.0, 15.0, -1.0, 5.0, 12.0, 1.0, 0.0);
    // The hole first, then the join: the merged top carries A's hole.
    let holed = difference(&left, &cutter, T).unwrap();
    let (r1, _) = run("holed plate joined", &holed, &right, Op::Union);
    check("holed plate joined", &r1, v, area, (10, 15, 7));
    // The join first, then the hole through the merged top.
    let (j, _) = run("plates joined", &left, &right, Op::Union);
    let r2 = difference(&j, &cutter, T).unwrap();
    check("joined plates holed", &r2, v, area, (10, 15, 7));
    // Off-centre over the old wall (x 20): the hole straddles where the wall was, one inner loop all the same.
    let straddle = difference(&j, &cyl(20.0, 15.0, -1.0, 5.0, 12.0, 1.0, 0.0), T).unwrap();
    check("joined plates holed over the old wall", &straddle, v, area, (10, 15, 7));
    for b in [&r1, &r2, &straddle] {
        assert_eq!((b.faces[plane_at(b, 10.0, true)].inner.len(), b.faces[plane_at(b, 0.0, false)].inner.len()), (1, 1));
    }
    assert_eq!(round_trip("holed plate joined", &r1), 0);
}

// --- (6) a plug filling a hole ----------------------------------------------------------------------------------------

#[test]
fn a_plug_filling_a_hole_of_its_radius_gives_the_box_back() {
    // The 40 x 30 x 10 plate with the r 5 through hole, joined with an r 5 plug exactly as long: the hole's wall and the
    // plug's side touch ON-opposite and go, the plug's caps merge into the plate's top and bottom (whose inner loops
    // were exactly the caps' rims): the box, (8, 12, 6), V 12000, A 3800.
    let holed = difference(&bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), T).unwrap();
    let (r, st) = run("plug", &holed, &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), Op::Union);
    assert_eq!(st.faces, 2, "top and bottom");
    check("plug", &r, 12000.0, 3800.0, (8, 12, 6));
}

// --- (7, 8) rule (A) on a circle and on a line, alone ------------------------------------------------------------------

#[test]
fn a_rim_or_an_edge_touched_at_one_point_from_outside_is_whole_again() {
    // The r 5 cylinder minus a box whose top corner touches its bottom rim at angle pi/3 from outside: at c83fa0188 the
    // rim came back as two arcs t 0..pi/3 and pi/3..2 pi (V 3, E 4: measured). Now the cylinder itself: (2, 3, 3), the
    // bottom circle one closed edge t 0..TAU on the seam vertex (the extrude's own convention), V 250 pi.
    let c = cyl(0.0, 0.0, 0.0, 5.0, 10.0, 1.0, 0.0);
    let (cx, cy) = (5.0 * (PI / 3.0).cos(), 5.0 * (PI / 3.0).sin());
    let (r, st) = run("rim touched", &c, &bx(cx, cy, -5.0, cx + 3.0, cy + 3.0, 0.0), Op::Difference);
    assert_eq!((st.faces, st.edges), (0, 1));
    check("rim touched", &r, 250.0 * PI, 150.0 * PI, (2, 3, 3));
    let circles: Vec<(f64, f64, u32, u32)> =
        r.edges.iter().filter(|e| matches!(e.curve, Curve::Circle { .. })).map(|e| (e.t0, e.t1, e.v[0], e.v[1])).collect();
    let want: Vec<(f64, f64, u32, u32)> =
        c.edges.iter().filter(|e| matches!(e.curve, Curve::Circle { .. })).map(|e| (e.t0, e.t1, e.v[0], e.v[1])).collect();
    println!("rim touched: circles {circles:?} (operand {want:?})");
    assert_eq!(circles.len(), 2);
    for (t0, t1, v0, v1) in &circles {
        assert_eq!(v0, v1, "closed");
        assert!(t0.abs() <= 1e-15 && (t1 - TAU).abs() <= 1e-15, "t 0..TAU: {t0} {t1}");
        let seam = r.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. })).unwrap();
        assert!(seam.v.contains(v0), "on the seam vertex");
    }
    // A 4-cube minus a diamond prism (a square turned 45 degrees, z -2..0) touching its bottom front edge at (2, 0, 0)
    // from outside: at c83fa0188 that edge came back as two (V 9, E 13: measured). Now the cube, (8, 12, 6), V 64.
    let diamond = prism(&[(2.0, 0.0), (1.0, -1.0), (2.0, -2.0), (3.0, -1.0)], -2.0, 0.0);
    let (r, st) = run("edge touched", &bx(0.0, 0.0, 0.0, 4.0, 4.0, 4.0), &diamond, Op::Difference);
    assert_eq!((st.faces, st.edges), (0, 1));
    check("edge touched", &r, 64.0, 96.0, (8, 12, 6));
}

// --- (9) bit-identity where nothing merges -----------------------------------------------------------------------------

fn cube(a: f64, at: (f64, f64, f64)) -> Brep {
    let mut b = box_(a, a, a, T).unwrap();
    shift(&mut b, Vec3::new(at.0, at.1, at.2));
    b
}

fn shift(b: &mut Brep, d: Vec3) {
    for v in &mut b.vertices {
        v.p = v.p + d;
    }
    for e in &mut b.edges {
        match &mut e.curve {
            Curve::Line { o, .. } => *o = *o + d,
            Curve::Circle { f, .. } | Curve::Ellipse { f, .. } => f.o = f.o + d,
            Curve::Nurbs(_) | Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => panic!(),
        }
    }
    for f in &mut b.faces {
        match &mut f.surface {
            Surface::Plane { f } | Surface::Cylinder { f, .. } | Surface::Cone { f, .. } | Surface::Sphere { f, .. } | Surface::Torus { f, .. } => {
                f.o = f.o + d
            }
        }
    }
}

/// (name, vertices, edges, faces, volume bits, area bits, centroid bits): MEASURED at c83fa0188 (before SR1348) by a
/// probe built against that tree (docs/dev/evidence/wave36-seat/vugmergeedge/probe-base.txt).
const BASE: [(&str, usize, usize, usize, u64, u64, [u64; 3]); 10] = [
    ("cube minus cube through one face", 16, 24, 11, 0x401c000000000000, 0x403bfffffffffffe, [0x3ff0000000000000, 0x3ff0000000000000, 0x3fedb6db6db6db6a]),
    ("cube union offset cube", 20, 30, 12, 0x402dffffffffffff, 0x4044ffffffffffff, [0x3ff8000000000000, 0x3ff8000000000000, 0x3ff8000000000000]),
    ("cube common offset cube", 8, 12, 6, 0x3ff0000000000001, 0x4017fffffffffffe, [0x3ff8000000000000, 0x3ff8000000000000, 0x3ff8000000000000]),
    ("plate minus through cylinder", 10, 15, 7, 0x4029b7812aeef4b5, 0x4048000000000003, [0x4000000000000000, 0x4000000000000000, 0x3fe0000000000000]),
    ("disjoint union", 16, 24, 12, 0x4000000000000000, 0x4027ffffffffffff, [0x4000000000000000, 0x3fe0000000000000, 0x3fe0000000000000]),
    ("flush hole up", 10, 15, 7, 0x40c5e74d08fb56be, 0x40aeea28c59d5436, [0x4034000000000000, 0x402e000000000000, 0x4014000000000000]),
    ("flush pocket", 10, 15, 8, 0x40c6d2eb9d3155e4, 0x40aeab53d14aa9c5, [0x4034000000000000, 0x402e000000000000, 0x4013ad69c1772b6f]),
    ("box boss", 16, 24, 11, 0x40c837fffffffffe, 0x40af180000000001, [0x4033ad6b5ad6b5ad, 0x402d9ce739ce739d, 0x4014f7bdef7bdef8]),
    ("cylinder boss", 10, 15, 8, 0x40c85b9e9435ff25, 0x40af28fdb9effea4, [0x4034000000000000, 0x402e000000000000, 0x4015358b18e8eadd]),
    ("notch", 14, 21, 9, 0x401bfffffffffffe, 0x4037ffffffffffff, [0x3fedb6db6db6db6d, 0x3fedb6db6db6db6f, 0x3fedb6db6db6db6d]),
];

#[test]
fn a_boolean_that_needs_no_merge_is_bit_identical_to_before() {
    let plate = || bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0);
    let mut tool = cylinder(1.0, 3.0, T).unwrap();
    shift(&mut tool, Vec3::new(2.0, 2.0, -1.0));
    let mut thru = box_(1.0, 1.0, 2.0, T).unwrap();
    shift(&mut thru, Vec3::new(0.5, 0.5, 1.0));
    let runs: [(&str, Brep, Brep, Op); 10] = [
        ("cube minus cube through one face", cube(2.0, (0.0, 0.0, 0.0)), thru, Op::Difference),
        ("cube union offset cube", cube(2.0, (0.0, 0.0, 0.0)), cube(2.0, (1.0, 1.0, 1.0)), Op::Union),
        ("cube common offset cube", cube(2.0, (0.0, 0.0, 0.0)), cube(2.0, (1.0, 1.0, 1.0)), Op::Intersection),
        ("plate minus through cylinder", box_(4.0, 4.0, 1.0, T).unwrap(), tool, Op::Difference),
        ("disjoint union", cube(1.0, (0.0, 0.0, 0.0)), cube(1.0, (3.0, 0.0, 0.0)), Op::Union),
        ("flush hole up", plate(), cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), Op::Difference),
        ("flush pocket", plate(), cyl(20.0, 15.0, 10.0, 5.0, 4.0, -1.0, 0.0), Op::Difference),
        ("box boss", plate(), bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0), Op::Union),
        ("cylinder boss", plate(), cyl(20.0, 15.0, 10.0, 5.0, 6.0, 1.0, 0.0), Op::Union),
        ("notch", bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), bx(1.0, 1.0, 1.0, 2.0, 2.0, 2.0), Op::Difference),
    ];
    for ((what, a, b, op), base) in runs.into_iter().zip(BASE) {
        assert_eq!(what, base.0);
        let (r, st) = run(what, &a, &b, op);
        assert_eq!((st.passes, st.faces, st.edges), (1, 0, 0), "{what}: nothing merged");
        assert!(r.faces.iter().all(|f| f.also.is_empty()), "{what}: no face lists a merged part");
        let m = properties(&r, T).unwrap();
        assert_eq!(
            (counts(&r), m.volume.to_bits(), m.area.to_bits(), [m.centroid.x.to_bits(), m.centroid.y.to_bits(), m.centroid.z.to_bits()]),
            ((base.1, base.2, base.3), base.4, base.5, base.6),
            "{what}: counts and mass bits as at c83fa0188"
        );
    }
}

// --- (10) idempotence and determinism ------------------------------------------------------------------------------------

#[test]
fn regularising_a_regularised_body_changes_nothing_and_the_same_operands_give_the_same_bytes() {
    let wall = || union(&bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), T).unwrap();
    let (r, r2) = (wall(), wall());
    assert_eq!(r, r2, "the same operands give the same Brep");
    assert_eq!(format!("{r:?}"), format!("{r2:?}"), "byte for byte");
    let m = properties(&r, T).unwrap();
    let bits = |b: &Brep| {
        let m = properties(b, T).unwrap();
        (counts(b), m.volume.to_bits(), m.area.to_bits())
    };
    // R u R: every face ON-same, kept once from R: R's own topology, nothing left to merge.
    let (rr, st) = run("R u R", &r, &r, Op::Union);
    assert_eq!((st.faces, st.edges), (0, 0));
    assert_eq!(bits(&rr), bits(&r));
    // R n (a box containing R): every face In, kept: R.
    let (ri, st) = run("R n big box", &r, &bx(-1.0, -1.0, -1.0, 3.0, 2.0, 2.0), Op::Intersection);
    assert_eq!((st.faces, st.edges), (0, 0));
    assert_eq!(bits(&ri), bits(&r));
    // R u (a far box): R's six faces and the box's six, nothing merged.
    let (rf, st) = run("R u far box", &r, &bx(5.0, 0.0, 0.0, 6.0, 1.0, 1.0), Op::Union);
    assert_eq!((st.faces, st.edges), (0, 0));
    assert_eq!(counts(&rf), (16, 24, 12));
    assert!(rel(properties(&rf, T).unwrap().volume, m.volume + 1.0) <= PIN);
    // The merge does not depend on the order of the operands' faces in the arena: the full wall's faces reversed in
    // their shell give the same counts.
    let (ba, _) = run("full wall B u A", &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), &bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), Op::Union);
    assert_eq!(counts(&ba), counts(&r));
}

// --- (12) names: the lift rule ---------------------------------------------------------------------------------------------

fn src_of(b: &Brep, f: usize) -> Source {
    b.faces[f].src.clone()
}

/// The face at x = `x` with its outward normal along +x.
fn x_face(b: &Brep, x: f64) -> usize {
    (0..b.faces.len())
        .find(|&i| matches!(b.faces[i].surface, Surface::Plane { f } if (f.o.x - x).abs() < 1e-9 && f.z.x.abs() > 0.5 && ((f.z.x > 0.0) != b.faces[i].reversed)))
        .expect("the +x face")
}

#[test]
fn a_reference_to_a_merged_face_follows_operand_zero_and_a_part_lifts_onto_the_merged_face() {
    // The SR1339 headline in brep terms: A = [0,1]^3, B = [1,2] x [0,1] x [0,1] (touching: the full wall) and B moved
    // to x 1.5..2.5 (apart).
    let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    let touch = union(&a, &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), T).unwrap();
    let apart = union(&a, &bx(1.5, 0.0, 0.0, 2.5, 1.0, 1.0), T).unwrap();
    assert_eq!(apart.solids.len(), 2);
    // Touching: ONE top; its src is A's (operand 0), its `also` exactly B's top (canonical: one entry).
    let top = plane_at(&touch, 1.0, true);
    let a_top = Source::Operand { k: 0, of: Box::new(src_of(&a, plane_at(&a, 1.0, true))) };
    let b_top = Source::Operand { k: 1, of: Box::new(Source::Name(brep_core::Name { op: brep_core::OpKind::Extrude, role: brep_core::Role::CapEnd, a: 0, b: 0 })) };
    assert_eq!(touch.faces[top].src, a_top);
    assert_eq!(touch.faces[top].also, vec![b_top.clone()]);
    let minted = touch.face_ref(top as u32).unwrap();
    assert_eq!(minted, Ref::Face(a_top.clone()), "a merged face mints its PRIMARY source");
    // (i) The reference minted on the merged top, after B moves off: operand 0's top (the body the feature was joined
    // into), never B's.
    let got = apart.resolve_face(&minted).expect("resolves apart");
    assert_eq!(apart.faces[got as usize].src, a_top, "A's top");
    assert!(matches!(apart.faces[got as usize].surface, Surface::Plane { f } if f.o.z == 1.0 && f.z.z > 0.5), "a top");
    // (ii) B's top minted apart, B moved back to touch: it lifts onto the merged top.
    let bt = apart.faces.iter().position(|f| f.src == b_top).expect("B's own top apart");
    let b_word = apart.face_ref(bt as u32).unwrap();
    assert_eq!(touch.resolve_face(&b_word), Ok(top as u32));
    // (iii) The edge between B's top and B's far side (x = 2.5 apart, x = 2 touching), minted apart, lifts.
    let far_apart = x_face(&apart, 2.5);
    let e_apart = (0..apart.edges.len() as u32).find(|&e| { let u = uses(&apart, e); u.contains(&(bt as u32)) && u.contains(&(far_apart as u32)) }).unwrap();
    let e_word = apart.edge_ref(e_apart).unwrap();
    let far_touch = x_face(&touch, 2.0);
    let want = (0..touch.edges.len() as u32).find(|&e| { let u = uses(&touch, e); u.contains(&(top as u32)) && u.contains(&(far_touch as u32)) }).unwrap();
    assert_eq!(touch.resolve_edge(&e_word), Ok(want));
    // (iv) The edge between the merged top and B's far side, minted touching, after B moves off: no edge of the parted
    // bodies is between A's top and B's far side, so it refuses NoSuch by name (that edge is gone).
    let t_word = touch.edge_ref(want).unwrap();
    assert_eq!(apart.resolve_edge(&t_word), Err(NameRefusal::NoSuch { kind: RefKind::Edge }));
}

#[test]
fn a_source_two_faces_answer_refuses_ambiguous_with_the_count_never_the_first() {
    // WHEN ONE SOURCE CAN ANSWER ON TWO FACES (the enumeration): (a) a face one boolean split into pieces that each keep
    // its source (SR1331's split face, unchanged); (b) one piece of such a face merged into a face of the other operand
    // (its source in that face's `also`) while another piece stands alone (its `src`) or is merged into a different
    // face (a second `also`). Chains add none: every part is wrapped in its operand at each boolean. (b) needs a face
    // of one operand split into kept pieces that touch DIFFERENT faces of the other operand; no fixture of this file's
    // shapes produces it (crossing bars, a U, towers each end in one merged face), so the rule is held on the full wall
    // with B's top source added by hand to a second face: resolution must count both.
    let mut r = union(&bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), T).unwrap();
    let top = plane_at(&r, 1.0, true);
    let b_top = r.faces[top].also[0].clone();
    let far = x_face(&r, 2.0);
    let far_src = r.faces[far].src.clone();
    let word = Ref::Edge(brep_core::EdgeRef { faces: sorted([b_top.clone(), far_src.clone()]), ends: None });
    assert_eq!(r.resolve_face(&Ref::Face(b_top.clone())), Ok(top as u32));
    let one = r.resolve_edge(&word).expect("one edge");
    let bottom = plane_at(&r, 0.0, false);
    r.faces[bottom].also.push(b_top.clone());
    assert_eq!(r.resolve_face(&Ref::Face(b_top.clone())), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }));
    assert_eq!(r.resolve_edge(&word), Err(NameRefusal::Ambiguous { kind: RefKind::Edge, count: 2 }));
    assert!(uses(&r, one).contains(&(top as u32)));
}

fn sorted(mut x: [Source; 2]) -> [Source; 2] {
    x.sort();
    x
}

// --- (13) the fillet's text at a vertex two faces meet --------------------------------------------------------------------

#[test]
fn a_fillet_at_a_vertex_only_two_faces_meet_says_so() {
    // A 4-cube with its vertical edge at (4, 0) split by a hand-added vertex at z = 2 (a body no boolean returns any
    // more, test 1): it validates; a fillet on either half refuses with the true text.
    let mut b = box_(4.0, 4.0, 4.0, T).unwrap();
    let e = (0..b.edges.len())
        .find(|&i| {
            let ed = &b.edges[i];
            let (p, q) = (b.vertices[ed.v[0] as usize].p, b.vertices[ed.v[1] as usize].p);
            (p.x - 4.0).abs() < 1e-9 && p.y.abs() < 1e-9 && (q.x - 4.0).abs() < 1e-9 && q.y.abs() < 1e-9
        })
        .unwrap();
    let ed = b.edges[e].clone();
    let mid = ed.curve.point((ed.t0 + ed.t1) * 0.5);
    let m = b.add_vertex(ed.name, mid);
    let n = b.add_edge(ed.name, ed.curve.clone(), (ed.t0 + ed.t1) * 0.5, ed.t1, m, ed.v[1]);
    b.edges[e].t1 = (ed.t0 + ed.t1) * 0.5;
    b.edges[e].v[1] = m;
    // Each co-edge of the old edge is followed (forward) or preceded (reversed) by one of the new half.
    let ces: Vec<usize> = (0..b.coedges.len()).filter(|&c| b.coedges[c].edge == e as u32).collect();
    for c in ces {
        let (lp, rev) = (b.coedges[c].loop_, b.coedges[c].reversed);
        b.coedges.push(brep_core::CoEdge { edge: n, reversed: rev, loop_: lp });
        let nc = (b.coedges.len() - 1) as u32;
        let l = &mut b.loops[lp as usize].coedges;
        let at = l.iter().position(|&x| x == c as u32).unwrap();
        if rev { l.insert(at, nc) } else { l.insert(at + 1, nc) }
    }
    validate(&b, T).expect("a degree-2 vertex validates");
    for id in [b.edges[e].id, b.edges[n as usize].id] {
        assert_eq!(fillet(&b, &[id], 1.0, T), Err(Refusal::Unsupported("fillet end vertex where only two faces meet")));
    }
}

// --- the LEFT AS TWO table (src/bool.rs module doc), one pin each ----------------------------------------------------------

#[test]
fn two_stacked_cylinders_are_one_whatever_their_seams() {
    // Old -> new (TOUCHING-BANDS, SR1669): left as two side faces with a ring between them, (0, (4, 6, 4)), and bit-identical to c83fa0188
    // in the test above, V 0x4055fdbbe9bba77e, A 0x405c463abeccb2aa, merges (1, 0, 0). One seam is turned to the other's now.
    let (lo, hi) = (cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0));
    for (a, b) in [(&lo, &hi), (&hi, &lo)] {
        let (r, st) = run("stacked seams apart", a, b, Op::Union);
        assert_eq!((st.passes, st.faces, st.edges, counts(&r)), (2, 1, 1, (2, 3, 3)));
        let m = properties(&r, T).unwrap();
        assert!(rel(m.volume, 28.0 * PI) < 1e-14 && rel(m.area, 36.0 * PI) < 1e-14, "{} {}", m.volume, m.area);
    }
}

#[test]
fn left_as_two_seams_that_neither_can_turn() {
    // VUG-BREP-MERGE-SEAMS: each cylinder's far rim is rounded, so its seam is the round's too and stays where it is.
    let round = |b: &Brep, z: f64| {
        let e = b.edges.iter().find(|e| matches!(&e.curve, Curve::Circle { f, .. } if (f.o.z - z).abs() < 1e-9)).unwrap().id;
        fillet(b, &[e], 0.5, T).unwrap()
    };
    let (lo, hi) = (round(&cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), 0.0), round(&cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0), 7.0));
    let (r, st) = run("both ends round", &lo, &hi, Op::Union);
    assert_eq!((st.faces, r.faces.len()), (0, 6));
    // One of them free: one side face.
    let (r, _) = run("one end round", &lo, &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0), Op::Union);
    assert_eq!(r.faces.len(), 4);
}

/// SR1669: a rod, and a second body with two bands on the rod's own cylinder: a longer rod standing on its end, which it only touches, and
/// a collar round its middle, which it overlaps; each on a seam of its own, in either order. With the collar's bore chamfered its seam is
/// fixed, so it is the one that has to be met, or the join would be refused as two cylinder faces that partly overlap.
#[test]
fn a_band_that_overlaps_is_met_before_one_that_touches() {
    let rod = cyl(0.0, 0.0, 0.0, 5.0, 10.0, 1.0, 0.0);
    let more = cyl(0.0, 0.0, 10.0, 5.0, 8.0, 1.0, 1.0);
    let collar = difference(&cyl(0.0, 0.0, 3.0, 8.0, 4.0, 1.0, 2.0), &cyl(0.0, 0.0, 2.0, 5.0, 6.0, 1.0, 2.0), T).unwrap();
    let bore: Vec<_> = collar.edges.iter().filter(|e| matches!(&e.curve, Curve::Circle { r, .. } if *r == 5.0)).map(|e| e.id).collect();
    let fixed = brep_core::chamfer(&collar, &bore, 0.5, 0.5, T).unwrap();
    let whole = PI * 25.0 * 18.0 + PI * (64.0 - 25.0) * 4.0;
    // Each chamfer takes a ring of section 1/8, its centroid 5 + 1/6 from the axis.
    let less = 2.0 * 0.125 * 2.0 * PI * (5.0 + 0.5 / 3.0);
    for (collar, want, faces) in [(&collar, whole, 7), (&fixed, whole - less, 9)] {
        for other in [union(&more, collar, T).unwrap(), union(collar, &more, T).unwrap()] {
            for (a, b) in [(&rod, &other), (&other, &rod)] {
                let r = union(a, b, T).unwrap_or_else(|e| panic!("{e:?}"));
                validate(&r, T).unwrap();
                assert!(rel(properties(&r, T).unwrap().volume, want) < 1e-14);
                assert_eq!(r.faces.len(), faces);
            }
        }
    }
}

/// SR1669: the words of the ring's corner points and of the turned seam's end name nothing now and are refused so.
#[test]
fn a_word_of_the_ring_that_went_is_refused() {
    let r = union(&cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0), T).unwrap();
    let (lo, hi, cap) = ("[operand 0 [swept extrude 7]]", "[operand 1 [swept extrude 7]]", "[operand 1 [extrude cap_end 0 0]]");
    for w in [format!("[vertex {lo} {lo} {hi}]"), format!("[vertex {lo} {hi} {hi}]"), format!("[vertex {cap} {hi} {hi}]")] {
        assert_eq!(r.resolve_vertex(&Ref::from_word(&w).unwrap()), Err(NameRefusal::NoSuch { kind: RefKind::Vertex }), "{w}");
    }
    // The ring's own word was refused, `Ambiguous`. The one side face answers to both parts now, so it is the word of its seam.
    let e = r.resolve_edge(&Ref::from_word(&format!("[edge {lo} {hi}]")).unwrap()).unwrap();
    assert!(matches!(r.edges[e as usize].curve, Curve::Line { .. }));
}

#[test]
fn left_as_two_u_adjacent_cylinder_pieces_are_refused_before_6c() {
    // VUG-BREP-MERGE-UCYL: two half cylinders (D profiles, r 2) back to back would leave two co-cylinder pieces adjacent
    // across lines; the co-surface rule refuses the pair first, so no result carries it today.
    let d = |s: f64| {
        let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: 2.0, start: s, sweep: PI };
        let at = |a: f64| Vec2::new(2.0 * a.cos(), 2.0 * a.sin());
        let (p, q) = (at(s), at(s + PI));
        let outer = PLoop {
            edges: vec![PEdge::Arc { arc, src: EntityId(0) }, PEdge::Line { from: Vec2::new(q.x, q.y), to: Vec2::new(p.x, p.y), src: EntityId(1) }],
            area: 2.0 * PI,
        };
        extrude(&Profile { outer, holes: Vec::new() }, &at_z(0.0), Vec3::Z, 1.0, T).unwrap()
    };
    let got = union(&d(-PI / 2.0), &d(PI / 2.0), T);
    assert!(matches!(got, Err(Refusal::Contact { what: "partial overlap of coincident cylinder faces", .. })), "{got:?}");
}

#[test]
fn left_as_two_a_merge_that_would_pinch() {
    // VUG-BREP-MERGE-PINCH: the 3 x 3 x 1 plate with a diamond boss whose corner touches the plate's back edge at
    // (1.5, 3, 1): the plate's top is one face whose hole touches its outer loop at that vertex. A 1 x 3 x 1 box joined
    // at x = 3: the fronts, backs and bottoms merge; the tops would make a loop through that vertex twice: left as two.
    let plate = bx(0.0, 0.0, 0.0, 3.0, 3.0, 1.0);
    let boss = prism(&[(1.5, 1.0), (2.0, 2.0), (1.5, 3.0), (1.0, 2.0)], 1.0, 2.0);
    let a = union(&plate, &boss, T).expect("plate with the touching boss");
    let (r, st) = run("pinch", &a, &bx(3.0, 0.0, 0.0, 4.0, 3.0, 1.0), Op::Union);
    println!("pinch: {:?} {:?}", counts(&a), counts(&r));
    assert_eq!(st.faces, 3, "front, back, bottom");
    let tops = (0..r.faces.len()).filter(|&i| matches!(r.faces[i].surface, Surface::Plane { f } if (f.o.z - 1.0).abs() < 1e-9 && f.z.z.abs() > 0.5)).count();
    assert_eq!(tops, 2, "the two tops stay two");
    validate(&r, T).unwrap();
    assert!(rel(properties(&r, T).unwrap().volume, 12.0 + 1.0) <= PIN, "V 9 + 1 (the diamond boss: diagonals 2 and 1, height 1) + 3");
}

#[test]
fn left_as_two_one_operands_own_split_faces() {
    // VUG-BREP-MERGE-SKETCH: A is a 2 x 1 x 1 prism whose front line the person split at x = 1 (five profile segments:
    // two coplanar front faces), joined with a 1 x 1 x 1 box at x 2..3. The tops, bottoms and backs merge; B's front
    // merges with A's second front; A's own edge at x = 1 between its two fronts stays, even with one of them merged.
    let a = prism(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 1.0), (0.0, 1.0)], 0.0, 1.0);
    assert_eq!(counts(&a).2, 7);
    let (r, _) = run("own split", &a, &bx(2.0, 0.0, 0.0, 3.0, 1.0, 1.0), Op::Union);
    let fronts = (0..r.faces.len()).filter(|&i| matches!(r.faces[i].surface, Surface::Plane { f } if f.o.y.abs() < 1e-9 && f.z.y.abs() > 0.5)).count();
    assert_eq!(fronts, 2, "A's split stays: two front faces");
    check("own split", &r, 3.0, 14.0, (10, 15, 7));
}

#[test]
fn left_as_two_a_vertex_ring_naming_a_merged_part() {
    // VUG-BREP-MERGE-VERTEX-LIFT: B's far top front corner minted apart names B's top, front and far side; touching,
    // B's top and front are merged into A's (their sources lifted, not the ring's), so the ring refuses NoSuch.
    let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    let apart = union(&a, &bx(1.5, 0.0, 0.0, 2.5, 1.0, 1.0), T).unwrap();
    let touch = union(&a, &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), T).unwrap();
    let v = apart.vertices.iter().position(|v| (v.p - Vec3::new(2.5, 0.0, 1.0)).mag() < 1e-9).unwrap();
    let word = apart.vertex_ref(v as u32).unwrap();
    assert_eq!(touch.resolve_vertex(&word), Err(NameRefusal::NoSuch { kind: RefKind::Vertex }));
}

#[test]
fn left_as_two_an_edge_more_than_two_faces_use() {
    // Not a merge: two boxes meeting only along an edge still refuse CoEdgeCount (uses 4), as at c83fa0188.
    let got = union(&bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), &bx(1.0, 1.0, 0.0, 2.0, 2.0, 1.0), T);
    assert!(matches!(got, Err(Refusal::CoEdgeCount { uses: 4, .. })), "{got:?}");
}

// --- the fixed point ------------------------------------------------------------------------------------------------------

#[test]
fn the_fixed_point_needs_more_than_one_pass() {
    // coincident.rs's all-four union: A's y = 0 face meets two pieces of B's y = 0 face, and a pass merges each face
    // at most once, so the second piece joins on the next pass: passes 3 (two that merge, one that does not).
    let a = bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
    let b = union(&bx(1.0, 0.0, 0.0, 3.0, 2.0, 2.0), &bx(0.0, 0.0, 2.0, 2.0, 2.0, 3.0), T).unwrap();
    let (r, st) = run("all four union", &a, &b, Op::Union);
    assert!(st.passes >= 3, "{st:?}");
    check("all four union", &r, 16.0, 40.0, (12, 18, 8));
}

// --- MEASURE condition 1: the round trip over every fixture ---------------------------------------------------------------

/// Every result body of this file.
fn fixtures() -> Vec<(&'static str, Brep)> {
    let u = |a: &Brep, b: &Brep| union(a, b, T).unwrap();
    let plate = bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0);
    let (left, right) = (bx(0.0, 0.0, 0.0, 20.0, 30.0, 10.0), bx(20.0, 0.0, 0.0, 40.0, 30.0, 10.0));
    let cutter = cyl(10.0, 15.0, -1.0, 5.0, 12.0, 1.0, 0.0);
    let holed = difference(&bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), T).unwrap();
    let (cx, cy) = (5.0 * (PI / 3.0).cos(), 5.0 * (PI / 3.0).sin());
    let diamond = prism(&[(2.0, 0.0), (1.0, -1.0), (2.0, -2.0), (3.0, -1.0)], -2.0, 0.0);
    let pinch_a = u(&bx(0.0, 0.0, 0.0, 3.0, 3.0, 1.0), &prism(&[(1.5, 1.0), (2.0, 2.0), (1.5, 3.0), (1.0, 2.0)], 1.0, 2.0));
    let l = u(&bx(1.0, 0.0, 0.0, 3.0, 2.0, 2.0), &bx(0.0, 0.0, 2.0, 2.0, 2.0, 3.0));
    vec![
        ("pad joined", u(&plate, &bx(0.0, 0.0, 0.0, 40.0, 30.0, 5.0))),
        ("cylinder pad joined", u(&cyl(0.0, 0.0, 0.0, 5.0, 10.0, 1.0, 0.0), &cyl(0.0, 0.0, 0.0, 5.0, 5.0, 1.0, 0.0))),
        ("full wall", u(&bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), &bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0))),
        ("partial wall", u(&bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), &bx(2.0, 1.0, 0.0, 4.0, 3.0, 2.0))),
        ("L", u(&bx(0.0, 0.0, 0.0, 2.0, 1.0, 1.0), &bx(0.0, 1.0, 0.0, 1.0, 2.0, 1.0))),
        ("stacked", u(&cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 0.0))),
        ("coaxial overlap", u(&cyl(0.0, 0.0, 0.0, 2.0, 10.0, 1.0, 0.0), &cyl(0.0, 0.0, 5.0, 2.0, 10.0, 1.0, 0.0))),
        ("box boss", u(&plate, &bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0))),
        ("cylinder boss", u(&plate, &cyl(20.0, 15.0, 10.0, 5.0, 6.0, 1.0, 0.0))),
        ("holed plate joined", u(&difference(&left, &cutter, T).unwrap(), &right)),
        ("joined plates holed", difference(&u(&left, &right), &cutter, T).unwrap()),
        ("plug", u(&holed, &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0))),
        ("rim touched", difference(&cyl(0.0, 0.0, 0.0, 5.0, 10.0, 1.0, 0.0), &bx(cx, cy, -5.0, cx + 3.0, cy + 3.0, 0.0), T).unwrap()),
        ("edge touched", difference(&bx(0.0, 0.0, 0.0, 4.0, 4.0, 4.0), &diamond, T).unwrap()),
        ("stacked seams apart", u(&cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0))),
        ("pinch", u(&pinch_a, &bx(3.0, 0.0, 0.0, 4.0, 3.0, 1.0))),
        ("own split", u(&prism(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 1.0), (0.0, 1.0)], 0.0, 1.0), &bx(2.0, 0.0, 0.0, 3.0, 1.0, 1.0))),
        ("all four union", u(&bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), &l)),
        ("L operand", l),
    ]
}

#[test]
fn every_entity_of_every_fixture_mints_and_resolves_back_or_refuses_ambiguous() {
    let mut total = 0;
    for (what, b) in fixtures() {
        let amb = round_trip(what, &b);
        println!("round trip {what}: V E F {:?}, merged faces {}, refused Ambiguous {amb}", counts(&b), b.faces.iter().filter(|f| !f.also.is_empty()).count());
        total += amb;
    }
    // Every merged face mints its primary source and resolves back. Old -> new (TOUCHING-BANDS, SR1669): 2 -> 0; the two were the two arcs of
    // the ring in "stacked seams apart", which ran between the same two vertices and bounded the same two faces. The ring is gone.
    println!("refused Ambiguous over every fixture: {total}");
    assert_eq!(total, 0);
}
