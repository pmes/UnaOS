//! VUGNAMES (LEDGER SR1331, plan arc M2, decision RD-2): a brep reference survives an upstream edit. A face carries
//! its SOURCE (the sketch entity it was swept from, the boolean operand it was kept from, the edge or vertex a blend
//! replaced); an edge or vertex is named by the faces that bound it; a reference that does not resolve refuses by name.
//!
//! References: the expected positions are closed forms read from the profile numbers (a corner (x, y) of the sketch
//! on the WORLD frame is (x, y, 0) on the start cap and (x, y, h) on an extrude's end cap; a revolve by pi about the
//! sketch's y axis sends (x, y, 0) to (-x, y, 0)); every other assertion is combinatorial (equality of references).

use brep_core::primitives::{box_, cylinder};
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop, Sketch, profiles};
use brep_core::{
    Arc2, Brep, Curve, EdgeRef, EntityId, Frame, Id, Name, NameRefusal, OP_WORDS, OpKind, Profile, ROLE_WORDS, Ref,
    RefKind, Role, Source, Surface, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, revolve, union,
};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

/// The worst distance of a resolved edge's end point from its closed form, measured on this suite, then pinned:
/// extrude 0 (the profile corners go through `Frame::at` unchanged, so exact), revolve 6.123e-15 mm (sin pi = 1.2e-16
/// times the 50 mm radius) pinned at 1e-14.
const EXTRUDE_PIN: f64 = 0.0;
const REVOLVE_PIN: f64 = 1e-14;

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(a: (f64, f64), b: (f64, f64), id: u32) -> PEdge {
    PEdge::Line { from: v2(a.0, a.1), to: v2(b.0, b.1), src: EntityId(id) }
}

/// A loop of lines and arcs with its signed area (shoelace of the starts plus each arc's circular segment).
fn lp(edges: Vec<PEdge>) -> PLoop {
    let n = edges.len();
    let mut area = 0.0;
    for k in 0..n {
        let (a, b) = (edges[k].start(), edges[(k + 1) % n].start());
        area += 0.5 * (a.x * b.y - b.x * a.y);
        if let PEdge::Arc { arc, .. } = edges[k] {
            area += 0.5 * arc.radius * arc.radius * (arc.sweep - arc.sweep.sin());
        }
    }
    PLoop { edges, area }
}

fn profile(outer: Vec<PEdge>, holes: Vec<Vec<PEdge>>) -> Profile {
    Profile { outer: lp(outer), holes: holes.into_iter().map(lp).collect() }
}

/// The w x h rectangle A (bottom), B (right), C (top), D (left) from (x0, 0), sketch entities 10..13.
fn abcd(x0: f64, w: f64, h: f64) -> Vec<PEdge> {
    let x1 = x0 + w;
    vec![line((x0, 0.0), (x1, 0.0), 10), line((x1, 0.0), (x1, h), 11), line((x1, h), (x0, h), 12), line((x0, h), (x0, 0.0), 13)]
}

/// The same rectangle with a segment E (entity 14) inserted before C (the B-C corner chamfered by 5) and the loop
/// rotated to start at E: E, C, D, A, B.
fn abcd_edited(x0: f64, w: f64, h: f64) -> Vec<PEdge> {
    let x1 = x0 + w;
    vec![
        line((x1, h - 5.0), (x1 - 5.0, h), 14),
        line((x1 - 5.0, h), (x0, h), 12),
        line((x0, h), (x0, 0.0), 13),
        line((x0, 0.0), (x1, 0.0), 10),
        line((x1, 0.0), (x1, h - 5.0), 11),
    ]
}

/// The D: a line L (entity 30) from (0, 0) to (20, 0) and the half circle K (entity 31) back over the top. Its two
/// sweep edges both lie between faces L and K, so their references carry the end rings.
fn d_shape() -> Profile {
    profile(vec![line((0.0, 0.0), (20.0, 0.0), 30), PEdge::Arc { arc: Arc2 { centre: v2(10.0, 0.0), radius: 10.0, start: 0.0, sweep: PI }, src: EntityId(31) }], vec![])
}

fn ext(p: &Profile, h: f64) -> Brep {
    extrude(p, &Frame::WORLD, Vec3::Z, h, T).expect("extrude")
}

fn swept(entity: u32) -> Source {
    Source::Swept { op: OpKind::Extrude, entity: EntityId(entity) }
}

fn ends(b: &Brep, e: u32) -> [Vec3; 2] {
    let ed = &b.edges[e as usize];
    [b.vertices[ed.v[0] as usize].p, b.vertices[ed.v[1] as usize].p]
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    (a - b).mag()
}

/// The worst distance of the edge's two ends from the expected pair, in either order.
fn ends_off(b: &Brep, e: u32, want: [Vec3; 2]) -> f64 {
    let [p, q] = ends(b, e);
    let fwd = dist(p, want[0]).max(dist(q, want[1]));
    let rev = dist(p, want[1]).max(dist(q, want[0]));
    fwd.min(rev)
}

/// The one edge slot whose two ends are the expected pair (to 1e-9).
fn edge_at(b: &Brep, want: [Vec3; 2]) -> u32 {
    let hits: Vec<u32> = (0..b.edges.len() as u32).filter(|&e| ends_off(b, e, want) < 1e-9).collect();
    assert_eq!(hits.len(), 1, "one edge at {want:?}");
    hits[0]
}

fn p3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A test-only translation of a Brep (vertices, curve origins, surface frames); the bool.rs suite's helper.
fn moved(mut b: Brep, d: Vec3) -> Brep {
    for v in &mut b.vertices {
        v.p = v.p + d;
    }
    for e in &mut b.edges {
        match &mut e.curve {
            Curve::Line { o, .. } => *o = *o + d,
            Curve::Circle { f, .. } | Curve::Ellipse { f, .. } => f.o = f.o + d,
            Curve::Nurbs(_) | Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => panic!("no NURBS edge here"),
        }
    }
    for f in &mut b.faces {
        match &mut f.surface {
            Surface::Plane { f }
            | Surface::Cylinder { f, .. }
            | Surface::Cone { f, .. }
            | Surface::Sphere { f, .. }
            | Surface::Torus { f, .. } => f.o = f.o + d,
        }
    }
    b
}

/// Every reference of a body by kind, in slot order; a reference that does not mint is reported with its slot.
fn refs(b: &Brep) -> (Vec<Result<Ref, NameRefusal>>, Vec<Result<Ref, NameRefusal>>, Vec<Result<Ref, NameRefusal>>) {
    (
        (0..b.vertices.len() as u32).map(|v| b.vertex_ref(v)).collect(),
        (0..b.edges.len() as u32).map(|e| b.edge_ref(e)).collect(),
        (0..b.faces.len() as u32).map(|f| b.face_ref(f)).collect(),
    )
}

/// Every reference mints, references of one kind are pairwise distinct, and each resolves to its own slot.
fn all_unique(what: &str, b: &Brep) -> Vec<Ref> {
    let (vs, es, fs) = refs(b);
    let mut out = Vec::new();
    for (kind, rs) in [(RefKind::Vertex, vs), (RefKind::Edge, es), (RefKind::Face, fs)] {
        let got: Vec<Ref> = rs
            .into_iter()
            .enumerate()
            .map(|(i, r)| r.unwrap_or_else(|e| panic!("{what}: {kind:?} {i} does not mint: {e:?}")))
            .collect();
        for i in 0..got.len() {
            for j in 0..i {
                assert_ne!(got[i], got[j], "{what}: {kind:?} {i} and {j} share a reference");
            }
            let back = match kind {
                RefKind::Vertex => b.resolve_vertex(&got[i]),
                RefKind::Edge => b.resolve_edge(&got[i]),
                RefKind::Face => b.resolve_face(&got[i]),
            };
            assert_eq!(back, Ok(i as u32), "{what}: {kind:?} {i} resolves to itself");
        }
        out.extend(got);
    }
    out
}

/// The bodies of test 2 (and the word round trip), each with its name.
fn bodies() -> Vec<(&'static str, Brep)> {
    let holed = profile(abcd(0.0, 40.0, 20.0), vec![vec![PEdge::Arc {
        arc: Arc2 { centre: v2(20.0, 10.0), radius: 4.0, start: 0.0, sweep: -TAU },
        src: EntityId(20),
    }]]);
    let ring = profile(abcd(10.0, 40.0, 20.0), vec![]);
    let full = revolve(&ring, &Frame::WORLD, v2(0.0, 0.0), v2(0.0, 1.0), TAU, T).expect("full revolve");
    let half = revolve(&ring, &Frame::WORLD, v2(0.0, 0.0), v2(0.0, -1.0), PI, T).expect("partial revolve");
    let sq = |a: f64| profile(vec![line((0.0, 0.0), (a, 0.0), 1), line((a, 0.0), (a, a), 2), line((a, a), (0.0, a), 3), line((0.0, a), (0.0, 0.0), 4)], vec![]);
    let a = ext(&sq(2.0), 2.0);
    let un = union(&a, &moved(a.clone(), p3(1.0, 1.0, 1.0)), T).expect("union");
    let plate = ext(&sq(4.0), 1.0);
    let cut = difference(&plate, &moved(cylinder(1.0, 3.0, T).unwrap(), p3(2.0, 2.0, -1.0)), T).expect("difference");
    let cube = ext(&sq(10.0), 10.0);
    let top_front = cube.edges[edge_at(&cube, [p3(0.0, 0.0, 10.0), p3(10.0, 0.0, 10.0)]) as usize].id;
    let one = fillet(&cube, &[top_front], 2.0, T).expect("fillet");
    let all: Vec<Id> = cube.edges.iter().map(|e| e.id).collect();
    let twelve = fillet(&cube, &all, 1.0, T).expect("twelve-edge fillet");
    let bplate = box_(40.0, 40.0, 10.0, T).unwrap();
    let boss = union(&bplate, &moved(cylinder(10.0, 25.0, T).unwrap(), p3(20.0, 20.0, 5.0)), T).expect("boss");
    let rim = boss
        .edges
        .iter()
        .find(|e| matches!(e.curve, Curve::Circle { r, .. } if (r - 10.0).abs() < 1e-9) && (boss.vertices[e.v[0] as usize].p.z - 30.0).abs() < 1e-9)
        .expect("the boss top rim")
        .id;
    let torus = fillet(&boss, &[rim], 2.0, T).expect("torus fillet");
    let cham = chamfer(&cube, &[top_front], 2.0, 3.0, T).expect("chamfer");
    vec![
        ("extrude with a hole", ext(&holed, 10.0)),
        ("extrude of the D", ext(&d_shape(), 5.0)),
        ("full revolve", full),
        ("partial revolve", half),
        ("union of two offset cubes", un),
        ("plate minus a through cylinder", cut),
        ("one-edge fillet", one),
        ("twelve-edge fillet", twelve),
        ("boss top rim fillet", torus),
        ("chamfer", cham),
    ]
}

// ---- 1. the motivating case ----

#[test]
fn a_named_edge_survives_an_inserted_segment_and_a_rotated_loop() {
    let (b1, b2) = (ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 10.0), ext(&profile(abcd_edited(0.0, 40.0, 20.0), vec![]), 10.0));
    // Corners untouched by the edit: (40, 0) between A and B, (0, 20) between C and D, (0, 0) between D and A.
    let sweep = |x: f64, y: f64| [p3(x, y, 0.0), p3(x, y, 10.0)];
    let cases = [
        ("edge (A, B)", sweep(40.0, 0.0)),
        ("edge (C, D)", sweep(0.0, 20.0)),
        ("edge (D, A)", sweep(0.0, 0.0)),
        ("cap-start edge of A", [p3(0.0, 0.0, 0.0), p3(40.0, 0.0, 0.0)]),
    ];
    let mut worst: f64 = 0.0;
    for (what, want) in cases {
        let r = b1.edge_ref(edge_at(&b1, want)).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let e2 = b2.resolve_edge(&r).unwrap_or_else(|e| panic!("{what} on the edited body: {e:?}"));
        let off = ends_off(&b2, e2, want);
        worst = worst.max(off);
        assert!(off <= EXTRUDE_PIN, "{what}: the resolved edge is {off} off its closed-form ends");
    }
    let ab = b1.edge_ref(edge_at(&b1, sweep(40.0, 0.0))).unwrap();
    assert_eq!(ab, Ref::Edge(EdgeRef { faces: [swept(10), swept(11)], ends: None }), "named by its two source faces");
    // Face A resolves to the y = 0 side of the edited body.
    let fa = b1.face_ref(b1.faces.iter().position(|f| f.src == swept(10)).unwrap() as u32).unwrap();
    let f2 = b2.resolve_face(&fa).unwrap() as usize;
    let face = &b2.faces[f2];
    let ys: Vec<f64> = b2.face_loops(f2 as u32).flat_map(|l| b2.loops[l as usize].coedges.clone()).map(|c| b2.vertices[b2.coedge_ends(c).0 as usize].p.y).collect();
    assert!(matches!(face.surface, Surface::Plane { .. }) && ys.len() == 4 && ys.iter().all(|&y| y == 0.0), "face A is the y = 0 side: {ys:?}");
    println!("VUGNAMES extrude: worst end-point distance after the edit = {worst:e} (pinned {EXTRUDE_PIN:e})");
}

#[test]
fn a_named_edge_survives_the_edit_through_a_reflecting_revolve() {
    // axis_d = (0, -1) makes the meridian map reflect, so build.rs reverses the loops (and their sources) before use.
    let rev = |p: &Profile| revolve(p, &Frame::WORLD, v2(0.0, 0.0), v2(0.0, -1.0), PI, T).expect("revolve");
    let (b1, b2) = (rev(&profile(abcd(10.0, 40.0, 20.0), vec![])), rev(&profile(abcd_edited(10.0, 40.0, 20.0), vec![])));
    // The sweep circle of a corner (x, y) runs from (x, y, 0) to (-x, y, 0).
    let circle = |x: f64, y: f64| [p3(x, y, 0.0), p3(-x, y, 0.0)];
    let mut worst: f64 = 0.0;
    for (what, want) in [("circle (A, B)", circle(50.0, 0.0)), ("circle (C, D)", circle(10.0, 20.0)), ("circle (D, A)", circle(10.0, 0.0))] {
        let e1 = (0..b1.edges.len() as u32).find(|&e| matches!(b1.edges[e as usize].curve, Curve::Circle { .. }) && ends_off(&b1, e, want) < 1e-9).expect(what);
        let r = b1.edge_ref(e1).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let e2 = b2.resolve_edge(&r).unwrap_or_else(|e| panic!("{what} on the edited body: {e:?}"));
        assert!(matches!(b2.edges[e2 as usize].curve, Curve::Circle { .. }), "{what}: a circle");
        let off = ends_off(&b2, e2, want);
        worst = worst.max(off);
        assert!(off <= REVOLVE_PIN, "{what}: the resolved edge is {off} off its closed-form ends");
    }
    println!("VUGNAMES revolve: worst end-point distance after the edit = {worst:e} (pinned {REVOLVE_PIN:e})");
}

#[test]
fn the_index_name_of_the_same_edge_moves_after_the_edit() {
    // Today's index form: the sweep edge at the start of loop 0's segment 1.
    let n = Name { op: OpKind::Extrude, role: Role::Sweep, a: 0, b: 1 };
    let (b1, b2) = (ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 10.0), ext(&profile(abcd_edited(0.0, 40.0, 20.0), vec![]), 10.0));
    let one = |b: &Brep| {
        let hits: Vec<u32> = b.edges_named(n).collect();
        assert_eq!(hits.len(), 1);
        hits[0]
    };
    let at_b = [p3(40.0, 0.0, 0.0), p3(40.0, 0.0, 10.0)];
    assert!(ends_off(&b1, one(&b1), at_b) < 1e-9, "on build 1 the index name is the A-B corner");
    assert!(ends_off(&b2, one(&b2), at_b) > 1.0, "on the edited body the same index name is another corner");
    // The source reference of the same edge does not move.
    let r = b1.edge_ref(one(&b1)).unwrap();
    assert!(ends_off(&b2, b2.resolve_edge(&r).unwrap(), at_b) < 1e-9);
}

// ---- 2. uniqueness ----

#[test]
fn every_reference_is_unique_and_resolves_to_itself() {
    for (what, b) in bodies() {
        let n = all_unique(what, &b).len();
        assert_eq!(n, b.vertices.len() + b.edges.len() + b.faces.len(), "{what}");
    }
}

#[test]
fn two_operands_with_identical_local_sources_do_not_collide() {
    let sq = profile(vec![line((0.0, 0.0), (2.0, 0.0), 1), line((2.0, 0.0), (2.0, 2.0), 2), line((2.0, 2.0), (0.0, 2.0), 3), line((0.0, 2.0), (0.0, 0.0), 4)], vec![]);
    let a = ext(&sq, 2.0);
    let b = moved(a.clone(), p3(1.0, 1.0, 1.0));
    let srcs = |x: &Brep| x.faces.iter().map(|f| f.src.clone()).collect::<Vec<_>>();
    assert_eq!(srcs(&a), srcs(&b), "the two operands carry identical local sources");
    let names = |x: &Brep| x.faces.iter().map(|f| f.name).collect::<Vec<_>>();
    assert_eq!(names(&a), names(&b), "and identical Names");
    let r = union(&a, &b, T).expect("union");
    let k = |s: &Source| match s {
        Source::Operand { k, .. } => *k,
        other => panic!("a boolean face without an operand: {other:?}"),
    };
    let (k0, k1) = (r.faces.iter().filter(|f| k(&f.src) == 0).count(), r.faces.iter().filter(|f| k(&f.src) == 1).count());
    assert_eq!((k0, k1), (6, 6), "six faces from each operand");
    for f in r.faces.iter().filter(|f| k(&f.src) == 0) {
        let Source::Operand { of, .. } = &f.src else { unreachable!() };
        let twin = Source::Operand { k: 1, of: of.clone() };
        assert!(r.faces.iter().any(|g| g.src == twin), "operand 1 has the same local source {of:?}");
        assert_eq!(r.faces.iter().filter(|g| g.name == f.name).count(), 2, "the Name alone collides");
    }
    all_unique("union", &r);
}

#[test]
fn a_cut_edge_whose_index_name_is_ambiguous_has_a_unique_source_reference() {
    // The document-booleans case: body and cutter swept from profiles with the same entities, so after the cut the
    // body's and the cutter's kept edges share index Names (`edges_named` finds two). Operand k separates them.
    let sq = |a: f64| profile(vec![line((0.0, 0.0), (a, 0.0), 1), line((a, 0.0), (a, a), 2), line((a, a), (0.0, a), 3), line((0.0, a), (0.0, 0.0), 4)], vec![]);
    let body = ext(&sq(2.0), 2.0);
    let cutter = moved(ext(&sq(1.0), 2.0), p3(0.5, 0.5, 1.0));
    let r = difference(&body, &cutter, T).expect("difference");
    let ambiguous: Vec<u32> = (0..r.edges.len() as u32).filter(|&e| r.edges_named(r.edges[e as usize].name).count() > 1).collect();
    assert!(!ambiguous.is_empty(), "under index names some edge of the cut body is ambiguous");
    for e in ambiguous {
        assert!(matches!(r.resolve_edge(&Ref::Name(r.edges[e as usize].name)), Err(NameRefusal::Ambiguous { kind: RefKind::Edge, .. })));
        let rf = r.edge_ref(e).unwrap_or_else(|x| panic!("edge {e}: {x:?}"));
        assert_eq!(r.resolve_edge(&rf), Ok(e), "edge {e} resolves to itself by its sources");
    }
    // A cutter wall's floor edge: the bottom of the pocket (cutter cap_start, operand 1) against a cutter side.
    let rf = r.edge_ref(edge_at(&r, [p3(0.5, 0.5, 1.0), p3(1.5, 0.5, 1.0)])).unwrap();
    let Ref::Edge(k) = &rf else { panic!() };
    assert!(k.faces.iter().all(|s| matches!(s, Source::Operand { k: 1, .. })), "both faces are the cutter's: {rf:?}");
    all_unique("cube minus a pocket", &r);
}

#[test]
fn a_slot_cut_clean_through_refuses_its_split_faces_by_name_and_names_the_rest() {
    // A 40 x 20 x 4 plate with a slot x in [15, 25] cut through its whole width and depth: the top, the bottom and the
    // two long sides (A: y = 0, C: y = 20) are each split into two faces carrying one source.
    let plate = ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 4.0);
    let slot = moved(box_(10.0, 22.0, 6.0, T).unwrap(), p3(15.0, -1.0, -1.0));
    let r = difference(&plate, &slot, T).expect("difference");
    let op0 = |s: Source| Source::Operand { k: 0, of: Box::new(s) };
    let cap = |role: Role| Source::Name(Name { op: OpKind::Extrude, role, a: 0, b: 0 });
    for s in [op0(cap(Role::CapEnd)), op0(cap(Role::CapStart)), op0(swept(10)), op0(swept(12))] {
        let fs: Vec<u32> = (0..r.faces.len() as u32).filter(|&f| r.faces[f as usize].src == s).collect();
        assert_eq!(fs.len(), 2, "{s:?} is split in two");
        for f in fs {
            assert_eq!(r.face_ref(f), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }), "{s:?}");
        }
        assert_eq!(r.resolve_face(&Ref::Face(s.clone())), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }));
    }
    // The faces that were not split mint: the two ends (B, D) and the two slot walls.
    let minted: Vec<u32> = (0..r.faces.len() as u32).filter(|&f| r.face_ref(f).is_ok()).collect();
    assert_eq!(minted.len(), 4, "B, D and the two walls");
    for f in &minted {
        assert_eq!(r.resolve_face(&r.face_ref(*f).unwrap()), Ok(*f));
    }
    // Every edge and every vertex still mints (an edge on a split face is told apart by its end rings).
    for e in 0..r.edges.len() as u32 {
        let rf = r.edge_ref(e).unwrap_or_else(|x| panic!("edge {e}: {x:?}"));
        assert_eq!(r.resolve_edge(&rf), Ok(e));
    }
    for v in 0..r.vertices.len() as u32 {
        assert_eq!(r.resolve_vertex(&r.vertex_ref(v).unwrap()), Ok(v));
    }
    println!("VUGNAMES slot: faces {} (minted {}), edges {} (all minted), vertices {} (all minted)", r.faces.len(), minted.len(), r.edges.len(), r.vertices.len());
}

// ---- 3. a dimension edit ----

#[test]
fn a_dimension_edit_keeps_every_reference() {
    let base = ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 10.0);
    let names = |b: &Brep| -> Vec<Name> { b.vertices.iter().map(|v| v.name).chain(b.edges.iter().map(|e| e.name)).chain(b.faces.iter().map(|f| f.name)).collect() };
    for (what, b) in [("length 10 -> 25", ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 25.0)), ("width 40 -> 55", ext(&profile(abcd(0.0, 55.0, 20.0), vec![]), 10.0))] {
        assert_eq!(refs(&b), refs(&base), "{what}: every reference identical");
        assert_eq!(names(&b), names(&base), "{what}: every Name identical");
    }
}

// ---- 4. a deleted source ----

#[test]
fn a_deleted_source_refuses_by_name() {
    let b1 = ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 10.0);
    // C (entity 12) deleted and redrawn as entity 20: the same line, a new entity.
    let mut redrawn = abcd(0.0, 40.0, 20.0);
    redrawn[2] = line((40.0, 20.0), (0.0, 20.0), 20);
    let b2 = ext(&profile(redrawn, vec![]), 10.0);
    let cd = b1.edge_ref(edge_at(&b1, [p3(0.0, 20.0, 0.0), p3(0.0, 20.0, 10.0)])).unwrap();
    let gone = Err(NameRefusal::SourceGone { src: swept(12) });
    assert_eq!(b2.resolve_edge(&cd), gone, "edge (C, D) names the gone entity, never the redrawn neighbour");
    assert_eq!(b2.resolve_face(&Ref::Face(swept(12))), gone);
    let cv = b1.vertex_ref(b1.vertices.iter().position(|v| v.p == p3(0.0, 20.0, 0.0)).unwrap() as u32).unwrap();
    assert_eq!(b2.resolve_vertex(&cv), gone, "the C-D corner names the gone entity too");
    let ab = b1.edge_ref(edge_at(&b1, [p3(40.0, 0.0, 0.0), p3(40.0, 0.0, 10.0)])).unwrap();
    assert!(ends_off(&b2, b2.resolve_edge(&ab).unwrap(), [p3(40.0, 0.0, 0.0), p3(40.0, 0.0, 10.0)]) < 1e-9, "(A, B) still resolves");
    // A reference of another kind is refused by kind.
    assert_eq!(b2.resolve_edge(&Ref::Face(swept(10))), Err(NameRefusal::WrongKind { want: RefKind::Edge, got: RefKind::Face }));
    assert_eq!(b2.edge_ref(999), Err(NameRefusal::NoSuch { kind: RefKind::Edge }));
}

// ---- 5. the word form ----

#[test]
fn words_round_trip_and_are_stable() {
    let spell = |e: EntityId| format!("l{}", e.0);
    let read = |w: &str| w.strip_prefix('l').and_then(|n| n.parse::<u32>().ok()).map(EntityId);
    let mut count = 0;
    for (what, b) in bodies() {
        for r in all_unique(what, &b) {
            let w = r.to_word();
            assert_eq!(Ref::from_word(&w).as_ref(), Ok(&r), "{what}: {w}");
            let w2 = r.to_word_with(&spell);
            assert_eq!(Ref::from_word_with(&w2, &read).as_ref(), Ok(&r), "{what}: {w2}");
            count += 1;
        }
    }
    println!("VUGNAMES words: {count} references round-tripped");
    // The end-ring form: the D's sweep edge at (20, 0), between L and K like its twin at (0, 0). Its start-cap ring
    // reads (cap_start, L, K), L the segment before the corner (the cube corner's (cap_start, D, A) order); the
    // end-cap ring reads the other way round, as the mirror view of the same corner must.
    let d = ext(&d_shape(), 5.0);
    let r = d.edge_ref(edge_at(&d, [p3(20.0, 0.0, 0.0), p3(20.0, 0.0, 5.0)])).unwrap();
    assert!(matches!(&r, Ref::Edge(EdgeRef { ends: Some(_), .. })), "{r:?}");
    assert_eq!(Ref::from_word(&r.to_word()).as_ref(), Ok(&r));
    assert_eq!(
        r.to_word(),
        "[edge [swept extrude 30] [swept extrude 31] [vertex [extrude cap_start 0 0] [swept extrude 30] [swept extrude 31]] [vertex [extrude cap_end 0 0] [swept extrude 31] [swept extrude 30]]]"
    );
    // Pinned literals.
    let b1 = ext(&profile(abcd(0.0, 40.0, 20.0), vec![]), 10.0);
    let cap_a = b1.edge_ref(edge_at(&b1, [p3(0.0, 0.0, 0.0), p3(40.0, 0.0, 0.0)])).unwrap();
    assert_eq!(cap_a.to_word(), "[edge [extrude cap_start 0 0] [swept extrude 10]]");
    assert_eq!(cap_a.to_word_with(&spell), "[edge [extrude cap_start 0 0] [swept extrude l10]]");
    let un = union(&box_(2.0, 2.0, 2.0, T).unwrap(), &moved(box_(2.0, 2.0, 2.0, T).unwrap(), p3(1.0, 1.0, 1.0)), T).unwrap();
    let side = un.faces.iter().position(|f| f.src == Source::Operand { k: 1, of: Box::new(Source::Name(Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 2 })) }).unwrap();
    assert_eq!(un.face_ref(side as u32).unwrap().to_word(), "[operand 1 [extrude side 0 2]]");
    let sq = profile(vec![line((0.0, 0.0), (10.0, 0.0), 1), line((10.0, 0.0), (10.0, 10.0), 2), line((10.0, 10.0), (0.0, 10.0), 3), line((0.0, 10.0), (0.0, 0.0), 4)], vec![]);
    let cube = ext(&sq, 10.0);
    let tf = cube.edges[edge_at(&cube, [p3(0.0, 0.0, 10.0), p3(10.0, 0.0, 10.0)]) as usize].id;
    let one = fillet(&cube, &[tf], 2.0, T).unwrap();
    let blend = one.faces.iter().position(|f| matches!(f.src, Source::Blend { .. })).unwrap();
    assert_eq!(one.face_ref(blend as u32).unwrap().to_word(), "[blend fillet [edge [extrude cap_end 0 0] [swept extrude 1]]]");
    let all: Vec<Id> = cube.edges.iter().map(|e| e.id).collect();
    let twelve = fillet(&cube, &all, 1.0, T).unwrap();
    let corner = twelve
        .faces
        .iter()
        .position(|f| matches!(&f.src, Source::Corner { vertex, .. } if vertex.ring.contains(&swept(1)) && vertex.ring.contains(&swept(4)) && vertex.ring.contains(&Source::Name(Name { op: OpKind::Extrude, role: Role::CapStart, a: 0, b: 0 }))))
        .unwrap();
    assert_eq!(twelve.face_ref(corner as u32).unwrap().to_word(), "[corner fillet [vertex [extrude cap_start 0 0] [swept extrude 4] [swept extrude 1]]]");
    // Name words: doc_core's spellings, copied from doc_core/src/lib.rs:429-447 (OP_KINDS, ROLES); D2 deletes that copy.
    let ops = [("extrude", OpKind::Extrude), ("revolve", OpKind::Revolve), ("boolean", OpKind::Boolean), ("import", OpKind::Import), ("fillet", OpKind::Fillet), ("chamfer", OpKind::Chamfer), ("sweep", OpKind::Sweep)];
    let roles = [("cap_start", Role::CapStart), ("cap_end", Role::CapEnd), ("side", Role::Side), ("seam", Role::Seam), ("sweep", Role::Sweep), ("section", Role::Section), ("entity", Role::Entity), ("blend", Role::Blend), ("trim", Role::Trim)];
    assert_eq!(OP_WORDS, ops);
    assert_eq!(ROLE_WORDS, roles);
    for (ow, op) in ops {
        for (rw, role) in roles {
            let n = Name { op, role, a: 7, b: 4_000_000_000 };
            let w = format!("{ow} {rw} 7 4000000000");
            assert_eq!(n.to_word(), w);
            assert_eq!(Name::from_word(&w), Ok(n));
        }
    }
    // Named word refusals.
    let refused = |w: &str| Ref::from_word(w).map(|_| ()).unwrap_err().what;
    assert_eq!(refused("[extrude sweep 0"), "unclosed [");
    assert_eq!(refused("[rim 0 0 0]"), "unknown tag");
    assert_eq!(refused("[extrude rim 0 0]"), "unknown role word");
    assert_eq!(refused("[extrude sweep x 1]"), "bad number");
    assert_eq!(refused("[extrude sweep -1 1]"), "bad number");
    assert_eq!(refused("[operand 2 [extrude side 0 1]]"), "operand index");
    assert_eq!(refused("[extrude sweep 0 1] x"), "trailing text");
    assert_eq!(refused("[extrude sweep 0 1] [extrude sweep 0 2]"), "trailing text");
    assert_eq!(refused("[vertex]"), "empty ring");
    assert_eq!(refused("[edge [extrude side 0 1]]"), "arity");
    assert_eq!(refused("[swept extrude q]"), "unknown entity");
    assert_eq!(refused("extrude sweep 0 1"), "expected [");
    assert_eq!(refused("[extrude sweep 0 1]]"), "unexpected ]");
    assert_eq!(refused("[edge [edge [extrude side 0 1] [extrude side 0 2]] [extrude side 0 3]]"), "not a face source");
    assert_eq!(Ref::from_word("[extrude sweep 0"), Err(brep_core::WordRefusal { at: 0, what: "unclosed [" }));
}

#[test]
fn an_old_four_word_reference_reads_as_before_and_upgrades() {
    // doc_core's CUBE fixture (doc_core/tests/doc.rs:423-438): points p1..p4 (EntityIds 0..3), lines l1..l4 (4..7),
    // the profile through sketch_core's own `profiles` (as replay finds it), extruded 10 along +z; its fillet words
    // (doc_core/tests/doc.rs:527) `edges=[[extrude cap_end 0 0] [extrude sweep 0 1]]`.
    let mut sk = Sketch::new();
    let p: Vec<EntityId> = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].iter().map(|&(x, y)| sk.add_point(x, y)).collect();
    for k in 0..4 {
        sk.add_line(p[k], p[(k + 1) % 4]).unwrap();
    }
    let prof = profiles(&sk, T).into_iter().next().expect("the square");
    let cube = ext(&prof, 10.0);
    for w in ["[extrude cap_end 0 0]", "[extrude sweep 0 1]"] {
        let old = Ref::from_word(w).unwrap();
        let Ref::Name(n) = old else { panic!("{w} reads as the index form") };
        let today: Vec<u32> = cube.edges_named(n).collect();
        assert_eq!(today.len(), 1, "{w}: today's rule finds one edge");
        let e = cube.resolve_edge(&old).expect(w);
        assert_eq!(e, today[0], "{w}: resolved as before");
        assert_eq!(old.to_word(), w, "{w}: written as before");
        // The upgrade: the resolved edge's source reference, which resolves to the same edge.
        let new = cube.edge_ref(e).unwrap();
        assert!(matches!(new, Ref::Edge(_)));
        assert_eq!(cube.resolve_edge(&Ref::from_word(&new.to_word()).unwrap()), Ok(e), "{w} -> {}", new.to_word());
        println!("VUGNAMES upgrade: {w} -> {}", new.to_word());
    }
}

#[test]
fn the_same_body_built_twice_gives_the_same_words_byte_for_byte() {
    let words = || -> Vec<String> {
        bodies().into_iter().flat_map(|(w, b)| all_unique(w, &b).into_iter().map(|r| r.to_word())).collect()
    };
    let (a, b) = (words(), words());
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.as_bytes(), y.as_bytes());
    }
}
