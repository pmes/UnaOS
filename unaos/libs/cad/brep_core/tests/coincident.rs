//! VUGCOINCIDENT (LEDGER SR1337): booleans whose operands' faces lie ON each other. A cutter exactly as long as the
//! plate is thick, a boss standing on a face, two boxes sharing a wall, coaxial cylinders of one radius: the coincident
//! faces are imprinted, their fragments classified ON-same / ON-opposite by the one table (`brep_core::select`), and
//! the result validates. Every number below is a closed form (named in the comment beside it: box V = l w h, A =
//! 2(lw + lh + wh); cylinder V = pi r^2 h, lateral area 2 pi r h, disc pi r^2). The tolerance each meets was MEASURED
//! on the first run (printed by `check`) and is pinned in `PIN_V` / `PIN_A`.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop, Sketch, profiles};
use brep_core::{
    Arc2, Brep, Class, Curve, EntityId, Frame, Op, Profile, Ref, Refusal, Source, Surface, Tol, Vec2, Vec3, difference,
    extrude, intersection, properties, select, tessellate, union, validate,
};
use brep_core::primitives::sphere;
use common::{manifold_chi, mesh_volume};
use std::f64::consts::PI;

const T: Tol = Tol::DEFAULT;
const CHORD: f64 = 0.05;
// The relative error each closed form meets, measured on the first run (worst over every case in this file, printed by
// `check`): volume 2.15e-15, area 6.39e-15. Pinned:
const PIN_V: f64 = 1e-14;
const PIN_A: f64 = 1e-14;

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

/// The box [x0, x1] x [y0, y1] x [z0, z1], an extrude of a rectangle (side faces sourced EntityId 0..3).
fn bx(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Brep {
    let p = Profile { outer: lines(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]), holes: Vec::new() };
    extrude(&p, &at_z(z0), Vec3::Z, z1 - z0, T).unwrap()
}

/// A circle of radius r about (cx, cy) extruded from z0 along `dir` (+1 / -1) by h; its seam at angle `start` (side
/// face sourced EntityId 7).
fn cyl(cx: f64, cy: f64, z0: f64, r: f64, h: f64, dir: f64, start: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep: 2.0 * PI };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(7) }], area: PI * r * r }, holes: Vec::new() };
    extrude(&p, &at_z(z0), Vec3::Z * dir, h, T).unwrap()
}

/// The 40 x 30 x 10 plate.
fn plate() -> Brep {
    bx(0.0, 0.0, 0.0, 40.0, 30.0, 10.0)
}

const PLATE_A: f64 = 2.0 * 1200.0 + 2.0 * (40.0 + 30.0) * 10.0;

fn rel(a: f64, b: f64) -> f64 {
    if b == 0.0 { a.abs() } else { ((a - b) / b).abs() }
}

/// Validate, volume and area against their closed forms, face count, and the tessellation witness (closed manifold,
/// mesh volume within chord x area). Prints the measured relative errors.
fn check(what: &str, r: &Brep, volume: f64, area: f64, faces: usize) {
    let rep = validate(r, T).unwrap_or_else(|e| panic!("{what}: validate {e:?}"));
    let m = properties(r, T).expect("mass");
    let (ev, ea) = (rel(m.volume, volume), rel(m.area, area));
    println!("{what}: volume {} rel {ev:e}, area {} rel {ea:e}, faces {}", m.volume, m.area, rep.faces);
    assert!(ev <= PIN_V, "{what}: volume {} vs {volume} (rel {ev:e})", m.volume);
    assert!(ea <= PIN_A, "{what}: area {} vs {area} (rel {ea:e})", m.area);
    assert_eq!(rep.faces, faces, "{what}: face count");
    let t = tessellate(r, CHORD, T).expect("tessellate");
    let chi: i64 = rep.genus.iter().map(|g| 2 - 2 * g).sum();
    assert_eq!(manifold_chi(&t.mesh).expect("manifold"), chi, "{what}: mesh chi");
    let mv = mesh_volume(&t.mesh);
    assert!((mv - volume).abs() <= CHORD * area, "{what}: mesh volume {mv} vs {volume}");
}

fn empty(what: &str, r: &Brep) {
    assert!(r.faces.is_empty() && r.solids.is_empty(), "{what}: the empty Brep, got {} faces", r.faces.len());
}

fn inner_loops(r: &Brep, z: f64) -> Vec<usize> {
    r.faces
        .iter()
        .filter(|f| matches!(f.surface, Surface::Plane { f: fr } if fr.z.z.abs() > 0.5 && (fr.o.z - z).abs() < 1e-9))
        .map(|f| f.inner.len())
        .collect()
}

// --- the flush cutter (the case SR1332 names) ----------------------------------------------------------------------

#[test]
fn a_hole_exactly_as_long_as_the_plate_is_thick_cuts_through() {
    // V = 12000 - pi 5^2 10; A = 2 (1200 - 25 pi) + 2 (40 + 30) 10 + 2 pi 5 10.
    let (v, a) = (12000.0 - 250.0 * PI, 2.0 * (1200.0 - 25.0 * PI) + 1400.0 + 100.0 * PI);
    let up = difference(&plate(), &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), T).expect("cutter from the bottom face up");
    check("hole up", &up, v, a, 7);
    assert_eq!((inner_loops(&up, 10.0), inner_loops(&up, 0.0)), (vec![1], vec![1]), "top and bottom one inner loop each");
    let down = difference(&plate(), &cyl(20.0, 15.0, 10.0, 5.0, 10.0, -1.0, 0.0), T).expect("cutter from the top face down");
    check("hole down", &down, v, a, 7);
    assert_eq!((inner_loops(&down, 10.0), inner_loops(&down, 0.0)), (vec![1], vec![1]));
    // Blind pocket from the top face down d = 4: V = 12000 - 25 pi 4; A = 3800 - 25 pi + 25 pi + 2 pi 5 4.
    let pocket = difference(&plate(), &cyl(20.0, 15.0, 10.0, 5.0, 4.0, -1.0, 0.0), T).expect("blind pocket");
    check("pocket", &pocket, 12000.0 - 100.0 * PI, PLATE_A + 40.0 * PI, 8);
}

#[test]
fn a_boss_standing_on_the_top_face_joins() {
    // Box boss 10 x 8 x 5: V = 12000 + 400; A = 3800 + 2 (80 + 50 + 40) - 2 x 80 (the contact gone from both).
    let r = union(&plate(), &bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0), T).expect("box boss");
    check("box boss", &r, 12400.0, PLATE_A + 340.0 - 160.0, 11);
    assert!(r.faces.iter().all(|f| !matches!(f.surface, Surface::Plane { f: fr } if (fr.o.z - 10.0).abs() < 1e-9 && fr.z.z < -0.5)), "no boss bottom left");
    // Cylinder boss r 5, h 6: V = 12000 + 150 pi; A = 3800 + (50 pi + 60 pi) - 2 x 25 pi.
    let c = union(&plate(), &cyl(20.0, 15.0, 10.0, 5.0, 6.0, 1.0, 0.0), T).expect("cylinder boss");
    check("cylinder boss", &c, 12000.0 + 150.0 * PI, PLATE_A + 60.0 * PI, 8);
}

// --- walls ----------------------------------------------------------------------------------------------------------

/// The flush pairs: (name, A, B, V(A u B), A(A u B), faces(A u B)). VUGMERGEEDGE (SR1348): coplanar outer faces of the
/// two operands are now ONE face (the merged face keeps operand 0's source and lists operand 1's in `also`), so each
/// union has the faces a person counts; before SR1348 they were left as two (10 / 12 / 11).
fn walls() -> Vec<(&'static str, Brep, Brep, f64, f64, usize)> {
    vec![
        // Full wall: two unit cubes side by side, V 2, A of the 2 x 1 x 1 box 10; the 2 x 1 x 1 box: 6 faces (was 10).
        ("full wall", bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0), 2.0, 10.0, 6),
        // Partial wall: 2-cubes offset by half a side; contact 1 x 2; V 16, A 24 + 24 - 4; the prism of an 8-gon
        // footprint: 8 sides + 2 = 10 faces (was 12).
        ("partial wall", bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), bx(2.0, 1.0, 0.0, 4.0, 3.0, 2.0), 16.0, 44.0, 10),
        // L: 2 x 1 x 1 and 1 x 1 x 1 on its back; contact 1; V 3, A 10 + 6 - 2; an L prism: 6 sides + 2 = 8 (was 11).
        ("L", bx(0.0, 0.0, 0.0, 2.0, 1.0, 1.0), bx(0.0, 1.0, 0.0, 1.0, 2.0, 1.0), 3.0, 14.0, 8),
    ]
}

#[test]
fn boxes_sharing_a_full_a_partial_wall_and_an_l_unite() {
    for (what, a, b, v, area, faces) in walls() {
        let r = union(&a, &b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        check(what, &r, v, area, faces);
        assert_eq!(r.solids.len(), 1, "{what}: one solid");
    }
}

#[test]
fn identical_and_wall_sharing_boxes_give_the_empty_brep_or_the_box() {
    let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    empty("box minus itself", &difference(&a, &a.clone(), T).expect("difference"));
    check("box union itself", &union(&a, &a.clone(), T).expect("union"), 1.0, 6.0, 6);
    check("box common itself", &intersection(&a, &a.clone(), T).expect("intersection"), 1.0, 6.0, 6);
    let wall = bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
    empty("box common wall-sharing box", &intersection(&a, &wall, T).expect("intersection"));
    check("box minus wall-sharing box", &difference(&a, &wall, T).expect("difference"), 1.0, 6.0, 6);
}

#[test]
fn solids_meeting_only_along_an_edge_or_at_a_vertex_refuse_by_name() {
    let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
    let edge = bx(1.0, 1.0, 0.0, 2.0, 2.0, 1.0);
    let got = union(&a, &edge, T);
    assert!(matches!(got, Err(Refusal::CoEdgeCount { uses: 4, .. })), "edge contact: {got:?}");
    check("edge contact, difference", &difference(&a, &edge, T).expect("difference"), 1.0, 6.0, 6);
    empty("edge contact, intersection", &intersection(&a, &edge, T).expect("intersection"));
    let corner = bx(1.0, 1.0, 1.0, 2.0, 2.0, 2.0);
    let got = union(&a, &corner, T);
    assert!(matches!(got, Err(Refusal::Contact { what: "solids meet at a vertex", .. })), "corner contact: {got:?}");
}

#[test]
fn a_corner_notch_flush_on_three_faces() {
    // 2-cube minus the unit cube at its far corner: V 8 - 1, A 24 (three unit squares out, three in); 3 L-shaped faces,
    // 3 untouched, 3 notch faces.
    let r = difference(&bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), &bx(1.0, 1.0, 1.0, 2.0, 2.0, 2.0), T).expect("notch");
    check("notch", &r, 7.0, 24.0, 9);
}

// --- coaxial cylinders of one radius -------------------------------------------------------------------------------

#[test]
fn coaxial_cylinders_of_one_radius_stack_and_cut() {
    let r2 = 2.0;
    // Stacked, heights 3 and 4: one cylinder V = pi 4 7, A = 2 pi 2 7 + 2 pi 4; the shared cap gone and, VUGMERGEEDGE
    // (SR1348), the two side faces one (seams on one generator): the cylinder's 3 faces (was 4).
    let lo = cyl(0.0, 0.0, 0.0, r2, 3.0, 1.0, 0.0);
    check("stacked", &union(&lo, &cyl(0.0, 0.0, 3.0, r2, 4.0, 1.0, 0.0), T).expect("stack"), 28.0 * PI, 36.0 * PI, 3);
    // Seams 1 rad apart: the shared circle is split at both seams, so each side face's top / bottom is a chain of two
    // arcs off its uniform u grid; tess.rs (VUGCOINCIDENT 2/2) zips the strip between the chains, and the mesh is
    // watertight with its volume within chord x area (`check`). SR1348 leaves these two side faces as two (their u
    // ranges start on different generators; owed VUG-BREP-MERGE-SEAMS): 4 faces, unchanged.
    let turned = union(&lo, &cyl(0.0, 0.0, 3.0, r2, 4.0, 1.0, 1.0), T).expect("stack, seams apart");
    check("stacked, seams 1 rad apart", &turned, 28.0 * PI, 36.0 * PI, 4);
    // Overlapping z 0..10 and 5..15 (seams on one generator).
    let a = cyl(0.0, 0.0, 0.0, r2, 10.0, 1.0, 0.0);
    let b = cyl(0.0, 0.0, 5.0, r2, 10.0, 1.0, 0.0);
    let short = 4.0 * PI * 5.0;
    let short_a = 2.0 * PI * 2.0 * 5.0 + 8.0 * PI;
    check("cylinder minus coaxial", &difference(&a, &b, T).expect("difference"), short, short_a, 3);
    check("cylinder common coaxial", &intersection(&a, &b, T).expect("intersection"), short, short_a, 3);
    // Union: A's side face kept whole (6b) and B's upper part, one face since SR1348 (abutting v ranges, one seam
    // generator), A's bottom, B's top: 3 faces (was 4).
    check("cylinder union coaxial", &union(&a, &b, T).expect("union"), 60.0 * PI, 60.0 * PI + 8.0 * PI, 3);
    empty("cylinder minus itself", &difference(&a, &a.clone(), T).expect("difference"));
}

#[test]
fn a_cylinder_side_off_its_u_grid_tessellates_watertight_and_converges() {
    // VUGCOINCIDENT 2/2: the stacked coaxial cylinders with seams 1 rad apart (r 2, heights 3 + 4). At each chord the
    // mesh is closed and edge-manifold (every directed edge once, its reverse present; chi = 2), and the triangle sums
    // approach the closed forms V = pi 4 7, A = 2 pi 2 7 + 2 pi 4 as the chord shrinks (the inscribed polygon's
    // deficit falls with the chord).
    let lo = cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0);
    let turned = union(&lo, &cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 1.0), T).unwrap();
    let (v, a) = (28.0 * PI, 36.0 * PI);
    let mut last = (f64::INFINITY, f64::INFINITY);
    for chord in [0.05, 0.01, 0.002] {
        let t = tessellate(&turned, chord, T).expect("tessellate");
        assert_eq!(manifold_chi(&t.mesh).expect("watertight"), 2, "chord {chord}");
        let mv = mesh_volume(&t.mesh);
        let ma: f64 = t
            .mesh
            .triangles
            .iter()
            .map(|tr| {
                let (p, q, r) = (t.mesh.positions[tr[0] as usize], t.mesh.positions[tr[1] as usize], t.mesh.positions[tr[2] as usize]);
                (q - p).cross(r - p).mag() * 0.5
            })
            .sum();
        let (ev, ea) = ((mv - v).abs(), (ma - a).abs());
        println!("chord {chord}: mesh volume {mv} (err {ev:e}), mesh area {ma} (err {ea:e}), {} triangles", t.mesh.triangles.len());
        assert!(ev <= chord * a && ea <= chord * a, "chord {chord}");
        assert!(ev < last.0 && ea < last.1, "chord {chord}: the error falls");
        last = (ev, ea);
    }
}

// --- the identities, every flush pair ------------------------------------------------------------------------------

/// Every flush pair of this file: (name, A, B).
fn pairs() -> Vec<(&'static str, Brep, Brep)> {
    let mut v = vec![
        ("hole", plate(), cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0)),
        ("pocket", plate(), cyl(20.0, 15.0, 10.0, 5.0, 4.0, -1.0, 0.0)),
        ("box boss", plate(), bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0)),
        ("cylinder boss", plate(), cyl(20.0, 15.0, 10.0, 5.0, 6.0, 1.0, 0.0)),
        ("notch", bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), bx(1.0, 1.0, 1.0, 2.0, 2.0, 2.0)),
        ("overlap boxes", bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), bx(1.0, 1.0, 0.0, 3.0, 3.0, 2.0)),
        ("coaxial", cyl(0.0, 0.0, 0.0, 2.0, 10.0, 1.0, 0.0), cyl(0.0, 0.0, 5.0, 2.0, 10.0, 1.0, 0.0)),
        ("stacked", cyl(0.0, 0.0, 0.0, 2.0, 3.0, 1.0, 0.0), cyl(0.0, 0.0, 3.0, 2.0, 4.0, 1.0, 0.0)),
    ];
    for (w, a, b, ..) in walls() {
        v.push((w, a, b));
    }
    v
}

fn mass(r: &Brep) -> (f64, f64, usize) {
    if r.faces.is_empty() {
        return (0.0, 0.0, 0);
    }
    let m = properties(r, T).expect("mass");
    (m.volume, m.area, r.faces.len())
}

/// (pair, faces of A u B, faces of B u A) where they differ. VUGMERGEEDGE (SR1348): none any more. Before it: hole
/// (6, 8: the plate with the cutter's two cap discs), pocket (6, 7: its top disc), notch (6, 9: three L faces, three
/// untouched and the small cube's three outer squares); a skin kept from the first operand is now merged into the face
/// around it, so A u B and B u A have the same face count for every pair (asserted below, the table empty).
const FACES_AB_BA: &[(&str, usize, usize)] = &[];

#[test]
fn union_commutes_and_a_is_its_difference_united_with_its_common() {
    for (what, a, b) in pairs() {
        let (ab, ba) = (union(&a, &b, T).expect("A u B"), union(&b, &a, T).expect("B u A"));
        let (x, y) = (mass(&ab), mass(&ba));
        println!("{what}: faces A u B {} B u A {}", x.2, y.2);
        assert!(rel(x.0, y.0) <= PIN_V && rel(x.1, y.1) <= PIN_A, "{what}: A u B {x:?} vs B u A {y:?}");
        // Face counts: equal, except where a same-side skin is kept from the FIRST operand (the table's rule), so a
        // skin inside a larger face of the other operand is one more face in one order (pinned per pair).
        let want = FACES_AB_BA.iter().find(|w| w.0 == what).map(|w| (w.1, w.2)).unwrap_or((x.2, x.2));
        assert_eq!((x.2, y.2), want, "{what}: faces of A u B, B u A");
        // V(A) = V((A - B) u (A n B)), the union computed: the two pieces share every cut face exactly.
        let (d, c) = (difference(&a, &b, T).expect("A - B"), intersection(&a, &b, T).expect("A n B"));
        let whole = if d.faces.is_empty() {
            c
        } else if c.faces.is_empty() {
            d
        } else {
            union(&d, &c, T).unwrap_or_else(|e| panic!("{what}: (A - B) u (A n B): {e:?}"))
        };
        validate(&whole, T).expect("the reunion validates");
        let (va, vw) = (properties(&a, T).unwrap().volume, mass(&whole).0);
        println!("{what}: V(A) {va} V((A-B) u (A n B)) {vw} rel {:e}", rel(vw, va));
        assert!(rel(vw, va) <= PIN_V, "{what}: {vw} vs {va}");
    }
}

// --- rigid transforms ----------------------------------------------------------------------------------------------

/// Rotate `p` about the unit axis `k` by `ang` (Rodrigues).
fn rot(k: Vec3, ang: f64, p: Vec3) -> Vec3 {
    let (c, s) = (ang.cos(), ang.sin());
    p * c + k.cross(p) * s + k * (k.dot(p) * (1.0 - c))
}

/// A test-only rigid motion of a Brep: rotation about `axis` (through the origin) by `ang`, then translation `t`.
fn moved(b: &Brep, axis: Vec3, ang: f64, t: Vec3) -> Brep {
    let k = axis.normalize().unwrap();
    let pt = |p: Vec3| rot(k, ang, p) + t;
    let dv = |d: Vec3| rot(k, ang, d);
    let fr = |f: &mut Frame| {
        f.o = pt(f.o);
        f.x = dv(f.x);
        f.y = dv(f.y);
        f.z = dv(f.z);
    };
    let mut b = b.clone();
    for v in &mut b.vertices {
        v.p = pt(v.p);
    }
    for e in &mut b.edges {
        match &mut e.curve {
            Curve::Line { o, dir } => {
                *o = pt(*o);
                *dir = dv(*dir);
            }
            Curve::Circle { f, .. } | Curve::Ellipse { f, .. } => fr(f),
            Curve::Nurbs(_) | Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_) => panic!("no NURBS edge here"),
        }
    }
    for f in &mut b.faces {
        match &mut f.surface {
            Surface::Plane { f } | Surface::Cylinder { f, .. } | Surface::Cone { f, .. } | Surface::Sphere { f, .. } | Surface::Torus { f, .. } => fr(f),
        }
    }
    b
}

#[test]
fn five_rigid_motions_give_the_same_results() {
    // Fixed-seed motions: axes off every principal axis, angles not multiples of pi / 2, translations of mixed
    // magnitude up to about 1e3.
    let motions = [
        (Vec3::new(0.3, -0.7, 0.648), 0.7311, Vec3::new(12.5, -3.25, 7.0)),
        (Vec3::new(-0.81, 0.17, 0.56), 2.0123, Vec3::new(-997.0, 431.5, 250.25)),
        (Vec3::new(0.12, 0.93, -0.35), 4.4501, Vec3::new(0.0625, 1003.0, -0.5)),
        (Vec3::new(0.57, 0.57, 0.59), 1.1937, Vec3::new(613.0, -821.0, 1000.0)),
        (Vec3::new(-0.44, -0.29, 0.85), 5.8712, Vec3::new(-0.01, 0.02, -0.03)),
    ];
    let mut worst: (f64, f64) = (0.0, 0.0);
    for (what, a, b) in pairs() {
        for op in [Op::Union, Op::Difference, Op::Intersection] {
            let run = |a: &Brep, b: &Brep| match op {
                Op::Union => union(a, b, T),
                Op::Difference => difference(a, b, T),
                Op::Intersection => intersection(a, b, T),
            };
            let base = mass(&run(&a, &b).unwrap_or_else(|e| panic!("{what} {op:?}: {e:?}")));
            for (i, (axis, ang, t)) in motions.iter().enumerate() {
                let r = run(&moved(&a, *axis, *ang, *t), &moved(&b, *axis, *ang, *t))
                    .unwrap_or_else(|e| panic!("{what} {op:?} motion {i}: {e:?}"));
                if !r.faces.is_empty() {
                    validate(&r, T).unwrap_or_else(|e| panic!("{what} {op:?} motion {i}: validate {e:?}"));
                }
                let m = mass(&r);
                let (ev, ea) = (rel(m.0, base.0), rel(m.1, base.1));
                worst = (worst.0.max(ev), worst.1.max(ea));
                assert_eq!(m.2, base.2, "{what} {op:?} motion {i}: faces");
                assert!(ev <= PIN_MOVED && ea <= PIN_MOVED, "{what} {op:?} motion {i}: {m:?} vs {base:?}");
            }
        }
    }
    println!("rigid motions: worst relative volume {:e}, area {:e}", worst.0, worst.1);
}
// Measured worst over 5 motions x every pair x three ops (a translation of 1e3 costs three decades of the 1e-16
// rounding): volume 1.57e-13, area 9.91e-14. Pinned:
const PIN_MOVED: f64 = 1e-12;

// --- the near-coincident band (MEASURE condition 1) ----------------------------------------------------------------

#[test]
fn the_near_coincident_band_never_returns_a_wrong_body() {
    // The flush cutter and the boss moved along z by d = s Tol.lin, s in +-{0, 0.5, 0.9, 1.0, 1.1, 2, 5, 10}. Closed
    // form for that offset: the cutter z in [d, 10 + d] removes pi 25 (10 - |d|); the boss z in [10 + d, 15 + d] adds
    // 400 less its overlap 80 max(-d, 0). A snapped (ON) result is the d = 0 body, so every result must lie within
    // |d| x the contact area (25 pi or 80) of the offset's closed form: no jump, no invalid body.
    let steps = [0.0, 0.5, 0.9, 1.0, 1.1, 2.0, 5.0, 10.0];
    println!("{:>6} {:>22} {:>22}", "s", "cutter V (faces)", "boss V (faces)");
    for sign in [1.0, -1.0] {
        for s in steps {
            let d = sign * s * T.lin;
            let cut = difference(&plate(), &cyl(20.0, 15.0, d, 5.0, 10.0, 1.0, 0.0), T);
            let boss = union(&plate(), &bx(5.0, 5.0, 10.0 + d, 15.0, 13.0, 15.0 + d), T);
            let show = |r: &Result<Brep, Refusal>| match r {
                Ok(b) => format!("{:.9} ({})", mass(b).0, b.faces.len()),
                Err(e) => format!("{e:?}"),
            };
            println!("{:>6} {:>22} {:>22}", sign * s, show(&cut), show(&boss));
            let want_cut = 12000.0 - 25.0 * PI * (10.0 - d.abs());
            let want_boss = 12400.0 - 80.0 * (-d).max(0.0);
            for (r, want, contact) in [(&cut, want_cut, 25.0 * PI), (&boss, want_boss, 80.0)] {
                if let Ok(b) = r {
                    validate(b, T).expect("a returned body validates");
                    let v = mass(b).0;
                    assert!((v - want).abs() <= d.abs() * contact * 1.0001 + want * PIN_V, "s {}: V {v} vs {want}", sign * s);
                }
            }
            // Between Tol and 2 Tol a sliver is left (the cutter's protruding end, the boss's sunk foot) whose every
            // point lies within Tol of the other solid's face: no sample can classify it, and the road refuses it by
            // name. At or under Tol the faces are ON (snapped); at 5 Tol and past, the old road with a real sliver.
            for r in [&cut, &boss] {
                match r {
                    Ok(_) => {}
                    Err(Refusal::Contact { what: brep_core::boolean::SLIVER | "sub-face sample on a boundary", .. })
                        if s > 1.0 && s <= 2.0 => {}
                    Err(e) => panic!("s {}: {e:?}", sign * s),
                }
            }
        }
    }
}

#[test]
fn a_sliver_thinner_than_the_tolerance_refuses_by_name() {
    // A cylinder through the plate whose bottom end hangs 1.5 Tol below the plate: united, its protruding band is 1.5e-6
    // tall, every point of it within Tol of the plate's bottom face, so no sample can say In or Out.
    let got = union(&plate(), &cyl(20.0, 15.0, -1.5 * T.lin, 5.0, 5.0, 1.0, 0.0), T);
    assert!(matches!(got, Err(Refusal::Contact { what: brep_core::boolean::SLIVER, .. })), "{got:?}");
    // 10 Tol below: a real band, 1e-5 tall, the old road: V = 12000 + pi 25 1e-5.
    let r = union(&plate(), &cyl(20.0, 15.0, -10.0 * T.lin, 5.0, 5.0, 1.0, 0.0), T).expect("a real band");
    validate(&r, T).unwrap();
    let v = properties(&r, T).unwrap().volume;
    assert!(rel(v, 12000.0 + 25.0 * PI * 1e-5) <= PIN_V, "{v}");
}

// --- the cases people draw (MEASURE condition 4) -------------------------------------------------------------------

#[test]
fn overhang_open_slot_side_coplanar_cutter_and_twin_pockets() {
    // A boss half over the plate's x = 40 edge: 10 x 10 x 5 at x 35..45; contact 5 x 10. V = 12000 + 500;
    // A = 3800 + 2 (100 + 50 + 50) - 2 x 50.
    let r = union(&plate(), &bx(35.0, 10.0, 10.0, 45.0, 20.0, 15.0), T).expect("overhang");
    check("overhang", &r, 12500.0, PLATE_A + 400.0 - 100.0, 12);
    // A slot open to the x = 0 side, flush with top, bottom and that side: 10 x 6 x 10. V = 12000 - 600;
    // A = 3800 - 3 x 60 (top, bottom, side openings) + 2 x 100 + 60 (the two walls and the end wall).
    let r = difference(&plate(), &bx(0.0, 12.0, 0.0, 10.0, 18.0, 10.0), T).expect("open slot");
    check("open slot", &r, 11400.0, PLATE_A - 180.0 + 260.0, 10);
    // A cutter whose x = 40 wall is coplanar with the plate's x = 40 side over z 5..10 (it rises past the top):
    // a rebate 10 x 20 x 5. V = 12000 - 1000; A = 3800 - 200 (top) - 100 (side) + 200 (floor) + 2 x 50 + 100.
    let r = difference(&plate(), &bx(30.0, 5.0, 5.0, 40.0, 25.0, 15.0), T).expect("rebate");
    check("rebate", &r, 11000.0, PLATE_A - 300.0 + 400.0, 10);
    // Two blind pockets 4 deep, floors coplanar at z = 6, overlapping by 5 x 5: V = 12000 - 4 (100 + 100 - 25);
    // A = 3800 - 175 (top opening) + 175 (floor) + 4 x (perimeter of the union footprint, 60). Faces: the plate's six,
    // the first floor (kept whole: its overlap with the second cutter's bottom is ON-opposite, kept by A - B, and 6b
    // re-merges it), the second floor's L, eight wall pieces. VUGMERGEEDGE (SR1348): the two floors (one per operand)
    // are one face: 15 (was 16): the plate's 6, one floor, the 8 walls of the union footprint.
    let p1 = difference(&plate(), &bx(5.0, 5.0, 6.0, 15.0, 15.0, 10.0), T).expect("pocket 1");
    let r = difference(&p1, &bx(10.0, 10.0, 6.0, 20.0, 20.0, 10.0), T).expect("pocket 2");
    check("twin pockets", &r, 12000.0 - 700.0, PLATE_A + 240.0, 15);
}

// --- chains: the result of a flush boolean is the operand of the next (MEASURE condition 2) -------------------------

/// The plate's top-cap reference minted before step 1, lifted through `n` booleans as operand 0.
fn top_after(n: usize) -> Ref {
    let p = plate();
    let fi = p.faces.iter().position(|f| matches!(f.surface, Surface::Plane { f: fr } if fr.z.z > 0.5)).unwrap();
    let mut s = match p.face_ref(fi as u32).unwrap() {
        Ref::Name(n) => Source::Name(n),
        Ref::Face(s) => s,
        r => panic!("{r:?}"),
    };
    for _ in 0..n {
        s = Source::Operand { k: 0, of: Box::new(s) };
    }
    Ref::Face(s)
}

#[test]
fn flush_booleans_chain() {
    // (a) plate - hole 1 - hole 2 (both flush), then a box boss on the top beside hole 1 (not touching it).
    // V = 12000 - 2 x 250 pi + 4 x 10 x 4.
    let h1 = difference(&plate(), &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), T).expect("hole 1");
    assert!(h1.resolve_face(&top_after(1)).is_ok(), "step 1: the top resolves");
    let h2 = difference(&h1, &cyl(8.0, 8.0, 10.0, 3.0, 10.0, -1.0, 0.0), T).expect("hole 2");
    check("hole 2", &h2, 12000.0 - 250.0 * PI - 90.0 * PI, PLATE_A - 2.0 * 25.0 * PI - 2.0 * 9.0 * PI + 100.0 * PI + 60.0 * PI, 8);
    assert!(h2.resolve_face(&top_after(2)).is_ok(), "step 2: the top resolves");
    let boss = union(&h2, &bx(26.0, 10.0, 10.0, 30.0, 20.0, 14.0), T).expect("boss beside hole 1");
    let v = 12000.0 - 340.0 * PI + 160.0;
    let a = PLATE_A - 68.0 * PI + 160.0 * PI + 2.0 * (40.0 + 40.0 + 16.0) - 2.0 * 40.0;
    check("boss beside hole", &boss, v, a, 13);
    assert!(boss.resolve_face(&top_after(3)).is_ok(), "step 3: the top resolves (one face, three inner loops)");
    // (b) a boss joined, then ONE flush cutter from the boss top to the plate bottom through both.
    // V = 12000 + 10 x 10 x 5 - pi 9 15.
    let j = union(&plate(), &bx(15.0, 10.0, 10.0, 25.0, 20.0, 15.0), T).expect("boss");
    let c = difference(&j, &cyl(20.0, 15.0, 0.0, 3.0, 15.0, 1.0, 0.0), T).expect("cutter through boss and plate");
    let a = PLATE_A + 400.0 - 200.0 - 2.0 * 9.0 * PI + 2.0 * PI * 3.0 * 15.0;
    check("boss then cut", &c, 12500.0 - 135.0 * PI, a, 12);
    assert!(j.resolve_face(&top_after(1)).is_ok() && c.resolve_face(&top_after(2)).is_ok(), "the top resolves");
    // (c) two notches meeting at a corner: the 2-cube minus [1,2]^3 then minus [1,2] x [0,1] x [1,2]: an L prism, V = 8 -
    // 1 - 1; A = 2 x 3 (the L caps) + 8 x 2 (the L's perimeter times its length). VUGMERGEEDGE (SR1348): the notch
    // walls x = 1 and floors z = 1, two coplanar faces each (one per cut), are one each: an L prism, 8 faces (was 10).
    let n1 = difference(&bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), &bx(1.0, 1.0, 1.0, 2.0, 2.0, 2.0), T).expect("notch 1");
    let n2 = difference(&n1, &bx(1.0, 0.0, 1.0, 2.0, 1.0, 2.0), T).expect("notch 2");
    check("two notches", &n2, 6.0, 22.0, 8);
}

// --- names (SR1331 through the coincident road) --------------------------------------------------------------------

#[test]
fn kept_fragments_carry_the_operand_they_were_kept_from() {
    let b = union(&plate(), &bx(5.0, 5.0, 10.0, 15.0, 13.0, 15.0), T).unwrap();
    let top = b.faces.iter().find(|f| f.inner.len() == 1).expect("the top with the boss's footprint");
    assert!(matches!(&top.src, Source::Operand { k: 0, .. }), "{:?}", top.src);
    let sides = b.faces.iter().filter(|f| matches!(&f.src, Source::Operand { k: 1, .. })).count();
    assert_eq!(sides, 5, "the boss's four sides and top");
    let h = difference(&plate(), &cyl(20.0, 15.0, 0.0, 5.0, 10.0, 1.0, 0.0), T).unwrap();
    let bore = h.faces.iter().find(|f| matches!(f.surface, Surface::Cylinder { .. })).unwrap();
    assert_eq!(bore.src, Source::Operand { k: 1, of: Box::new(Source::Swept { op: brep_core::OpKind::Extrude, entity: EntityId(7) }) });
    // The merged same-side skin: the boxes sharing their bottom plane; operand 0's bottom is ONE face after the union
    // and a reference minted on it before resolves.
    let a = bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
    let fi = a.faces.iter().position(|f| matches!(f.surface, Surface::Plane { f: fr } if fr.z.z < -0.5)).unwrap();
    let before = match a.face_ref(fi as u32).unwrap() {
        Ref::Name(n) => Source::Name(n),
        Ref::Face(s) => s,
        r => panic!("{r:?}"),
    };
    let u = union(&a, &bx(1.0, 1.0, 0.0, 3.0, 3.0, 2.0), T).unwrap();
    let got = u.resolve_face(&Ref::Face(Source::Operand { k: 0, of: Box::new(before.clone()) })).expect("resolves");
    assert!(matches!(u.faces[got as usize].surface, Surface::Plane { f } if f.z.z < -0.5));
    let theirs = u.resolve_face(&Ref::Face(Source::Operand { k: 1, of: Box::new(before) })).expect("B's L-shaped rest");
    // VUGMERGEEDGE (SR1348): B's L-shaped rest is merged into A's bottom (one plane, two operands), so B's word lifts to
    // the same face (the lift rule); before SR1348 it named a face of its own (assert_ne).
    assert_eq!(got, theirs);
}

// --- the table (MEASURE condition 5) -------------------------------------------------------------------------------

#[test]
fn the_table_is_pinned_and_every_result_is_regularised() {
    use Class::*;
    // The eight rows of `select`'s doc comment, columns union / intersection / difference.
    let rows: [(usize, Class, [Option<bool>; 3]); 8] = [
        (0, In, [None, Some(false), None]),
        (0, Out, [Some(false), None, Some(false)]),
        (0, OnSame, [Some(false), Some(false), None]),
        (0, OnOpposite, [None, None, Some(false)]),
        (1, In, [None, Some(false), Some(true)]),
        (1, Out, [Some(false), None, None]),
        (1, OnSame, [None, None, None]),
        (1, OnOpposite, [None, None, None]),
    ];
    for (k, c, want) in rows {
        let got = [select(Op::Union, k, c), select(Op::Intersection, k, c), select(Op::Difference, k, c)];
        assert_eq!(got, want, "operand {k} {c:?}");
    }
    // One fixture with all four classes: A the 2-cube; B an L of [1,3] x [0,2] x [0,2] (overlapping A: In, Out and
    // ON-same on y = 0, y = 2, z = 0) and [0,2] x [0,2] x [2,3] sitting on A's top (ON-opposite over x 0..1).
    // A double skin (an ON-same pair both kept) or an internal face (an ON-opposite pair both kept) would add its area
    // and break the closed forms below.
    let a = bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
    let b = union(&bx(1.0, 0.0, 0.0, 3.0, 2.0, 2.0), &bx(0.0, 0.0, 2.0, 2.0, 2.0, 3.0), T).expect("the L");
    // VUGMERGEEDGE (SR1348): the L is itself a union, now regularised: its xz profile is an 8-gon, 10 faces (was 12).
    check("L operand", &b, 12.0, 24.0 + 16.0 - 4.0, 10);
    // A u B = [0,3] x [0,2] x [0,2] plus [0,2] x [0,2] x [2,3]: V 16, A 32 + 16 - 8; a prism of a 6-gon xz profile, 8
    // faces (was 14).
    check("all four: union", &union(&a, &b, T).unwrap(), 16.0, 40.0, 8);
    // A n B = [1,2] x [0,2] x [0,2]: V 4, A 16.
    check("all four: intersection", &intersection(&a, &b, T).unwrap(), 4.0, 16.0, 6);
    // A - B = [0,1] x [0,2] x [0,2]: V 4, A 16.
    check("all four: difference", &difference(&a, &b, T).unwrap(), 4.0, 16.0, 6);
    // B - A = [2,3] x .. x [0,2] and [0,2] x .. x [2,3], joined only along the line x = 2, z = 2: refused.
    let got = difference(&b, &a, T);
    assert!(matches!(got, Err(Refusal::CoEdgeCount { uses: 4, .. })), "{got:?}");
}

// --- what stays refused, by name -----------------------------------------------------------------------------------

#[test]
fn what_the_road_does_not_settle_refuses_by_name() {
    // Coaxial half cylinders of one radius overlapping, one turned 1 rad (whole ones build since SR1652: tests/seam.rs).
    let half = |z: f64, s: f64| {
        let at = |a: f64| Vec2::new(2.0 * a.cos(), 2.0 * a.sin());
        let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: 2.0, start: s, sweep: PI };
        let edges = vec![PEdge::Arc { arc, src: EntityId(7) }, PEdge::Line { from: at(s + PI), to: at(s), src: EntityId(8) }];
        extrude(&Profile { outer: PLoop { edges, area: 2.0 * PI }, holes: Vec::new() }, &at_z(z), Vec3::Z, 10.0, T).unwrap()
    };
    let got = union(&half(0.0, 0.0), &half(5.0, 1.0), T);
    assert!(matches!(got, Err(Refusal::Contact { what: "partial overlap of coincident cylinder faces", .. })), "{got:?}");
    // Two identical spheres.
    let s = sphere(3.0, T).unwrap();
    let got = union(&s, &s.clone(), T);
    assert!(matches!(got, Err(Refusal::Contact { what: "coincident cone, sphere or torus faces", .. })), "{got:?}");
    // A cylinder lying on the plate (axis along x at height r): tangent along a line.
    let lying = moved(&cyl(0.0, 0.0, 0.0, 2.0, 30.0, 1.0, 0.0), Vec3::Y, PI / 2.0, Vec3::new(5.0, 15.0, 12.0));
    let got = union(&plate(), &lying, T);
    assert!(matches!(got, Err(Refusal::Contact { what, .. }) if what.contains("tangent")), "{got:?}");
    // Two parallel cylinders tangent along a line.
    let got = union(&cyl(0.0, 0.0, 0.0, 2.0, 10.0, 1.0, 0.0), &cyl(4.0, 0.0, 2.0, 2.0, 10.0, 1.0, 0.0), T);
    assert!(matches!(got, Err(Refusal::Contact { what, .. }) if what.contains("tangent")), "{got:?}");
}

// --- how a circle-profile extrude is seamed (MEASURE condition 7) --------------------------------------------------

#[test]
fn a_circle_profile_is_seamed_on_its_sketch_frame_x_axis() {
    // sketch_core's profile of a lone circle starts at angle 0, so its extrude's seam is the generator through
    // centre + r x (the sketch frame's x axis). Two coaxial circles drawn in sketches with the same x axis are seamed on
    // one generator; a sketch frame turned about the axis turns the seam, and the boolean turns it back (SR1652; refused before).
    let mut sk = Sketch::new();
    let c = sk.add_point(0.0, 0.0);
    sk.add_circle(c, 2.0).unwrap();
    let p = profiles(&sk, T).into_iter().next().expect("one profile");
    let PEdge::Arc { arc, .. } = &p.outer.edges[0] else { panic!("an arc") };
    println!("circle profile: start {} sweep {}", arc.start, arc.sweep);
    assert_eq!(arc.start, 0.0);
    let turned = Frame::new(Vec3::new(0.0, 0.0, 5.0), Vec3::Z, Vec3::new(1.0, 1.0, 0.0)).unwrap();
    let a = extrude(&p, &Frame::WORLD, Vec3::Z, 10.0, T).unwrap();
    let same = extrude(&p, &at_z(5.0), Vec3::Z, 10.0, T).unwrap();
    let rotated = extrude(&p, &turned, Vec3::Z, 10.0, T).unwrap();
    assert!(union(&a, &same, T).is_ok(), "same sketch x axis: one generator");
    let seam = |b: &Brep| b.faces.iter().find_map(|f| matches!(f.surface, Surface::Cylinder { .. }).then(|| f.surface.point(f.uv.unwrap().u0, 0.0))).unwrap();
    assert!((seam(&rotated) - seam(&same)).mag() > 1.5, "the turned sketch turns the seam");
    check("turned sketch x axis", &union(&a, &rotated, T).unwrap(), 60.0 * PI, 68.0 * PI, 3);
}
