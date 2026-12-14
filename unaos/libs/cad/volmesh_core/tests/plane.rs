//! VUGVOLMESH (SR1329): the 2D quality triangulation of a sketch profile.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use common::*;
use std::f64::consts::{PI, TAU};
use volmesh_core::{EntityId, Profile, Tri2, Vec2, Vec3, t6_area, triangulate};

/// A slot: two lines joined by two tangent half-circles (radius 5, centres (0,0) and (20,0)), material inside.
fn slot() -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let a1 = geom_core::Arc2 { centre: p(20.0, 0.0), radius: 5.0, start: -PI / 2.0, sweep: PI };
    let a2 = geom_core::Arc2 { centre: p(0.0, 0.0), radius: 5.0, start: PI / 2.0, sweep: PI };
    let edges = vec![
        PEdge::Line { from: p(0.0, -5.0), to: p(20.0, -5.0), src: EntityId(0) },
        PEdge::Arc { arc: a1, src: EntityId(1) },
        PEdge::Line { from: p(20.0, 5.0), to: p(0.0, 5.0), src: EntityId(2) },
        PEdge::Arc { arc: a2, src: EntityId(3) },
    ];
    Profile { outer: PLoop { edges, area: 200.0 + 25.0 * PI }, holes: vec![] }
}

/// A plate 60 x 40 with a central circular hole of radius 8.
fn plate_hole() -> Profile {
    Profile { outer: lines(&rect(0.0, 0.0, 60.0, 40.0)), holes: vec![circle(30.0, 20.0, 8.0, -TAU, 9)] }
}

fn area2(m: &Tri2, t: &[u32; 3]) -> f64 {
    let (a, b, c) = (m.nodes[t[0] as usize], m.nodes[t[1] as usize], m.nodes[t[2] as usize]);
    0.5 * (b - a).cross(c - a)
}

/// The six-node area of the 2D mesh: each triangle with its boundary-edge mids on the curve.
fn quadratic_mesh_area(m: &Tri2) -> f64 {
    let mut mids = std::collections::BTreeMap::new();
    for e in &m.boundary {
        mids.insert((e.a.min(e.b), e.a.max(e.b)), e.mid);
    }
    let v3 = |p: Vec2| Vec3::new(p.x, p.y, 0.0);
    m.tris
        .iter()
        .map(|t| {
            let c = [m.nodes[t[0] as usize], m.nodes[t[1] as usize], m.nodes[t[2] as usize]];
            let mid = |i: usize, j: usize| {
                let (a, b) = (t[i], t[j]);
                *mids.get(&(a.min(b), a.max(b))).unwrap_or(&((c[i] + c[j]) * 0.5))
            };
            t6_area(&[v3(c[0]), v3(c[1]), v3(c[2]), v3(mid(0, 1)), v3(mid(1, 2)), v3(mid(2, 0))])
        })
        .sum()
}

/// For each fixture: every triangle counter-clockwise; the smallest angle >= MIN_ANGLE_DEG (measured value printed
/// and pinned per fixture); every boundary node on its curve (distance to the circle <= 1e-12 r: the nodes are
/// computed ON the arc); the linear triangles' areas sum to the CHORD polygon's exact area (shoelace of the boundary
/// edges, 1e-12 relative), and the six-node triangles' areas to the closed form of the quadratic boundary (the exact
/// region minus / plus each arc piece's circular-minus-parabolic segment, 1e-12 relative, measured).
#[test]
fn quality_triangulations_of_the_fixtures() {
    let cases: Vec<(&str, Profile, f64, f64)> = vec![
        ("rectangle 30x20", Profile { outer: lines(&rect(0.0, 0.0, 30.0, 20.0)), holes: vec![] }, 600.0, 3.0),
        ("plate 60x40 hole r8", plate_hole(), 2400.0 - 64.0 * PI, 3.0),
        ("slot", slot(), 200.0 + 25.0 * PI, 1.5),
        ("quarter plate", quarter_plate(), 1e4 - 25.0 * PI, 6.0),
    ];
    for (name, p, exact, h) in cases {
        let m = triangulate(&p, h, 1_000_000, T).unwrap();
        assert!(m.tris.iter().all(|t| area2(&m, t) > 0.0), "{name}: a triangle is not counter-clockwise");
        println!("{name}: h {h}: {} nodes, {} triangles, {} boundary edges, min angle {:.3} deg", m.nodes.len(), m.tris.len(), m.boundary.len(), m.min_angle_deg);
        assert!(m.min_angle_deg >= volmesh_core::MIN_ANGLE_DEG, "{name}: min angle {}", m.min_angle_deg);
        // Boundary nodes and mids on the curves.
        for e in &m.boundary {
            let l = if e.loop_ == 0 { &p.outer } else { &p.holes[e.loop_ as usize - 1] };
            if let PEdge::Arc { arc, .. } = l.edges[e.segment as usize] {
                for q in [m.nodes[e.a as usize], m.nodes[e.b as usize], e.mid] {
                    let d = ((q - arc.centre).mag() - arc.radius).abs();
                    assert!(d <= 1e-12 * arc.radius, "{name}: node off its arc by {d:e}");
                }
                assert!((e.t1 - e.t0).abs() <= volmesh_core::MAX_ARC_STEP + 1e-12);
            }
        }
        let lin: f64 = m.tris.iter().map(|t| area2(&m, t)).sum();
        let chord: f64 = m.boundary.iter().map(|e| 0.5 * m.nodes[e.a as usize].cross(m.nodes[e.b as usize])).sum();
        println!("  linear area {lin} vs chord polygon {chord} (rel {:e})", rel(lin, chord));
        assert!(rel(lin, chord) < 1e-12);
        let quad = quadratic_mesh_area(&m);
        let pred = quadratic_area(exact, &m, &p);
        println!("  six-node area {quad} vs quadratic closed form {pred} (rel {:e}); exact {exact} (rel {:e})", rel(quad, pred), rel(quad, exact));
        assert!(rel(quad, pred) < 1e-12, "{name}");
    }
}

/// The same input twice gives the same bits (no hash order anywhere).
#[test]
fn triangulation_is_deterministic() {
    let p = plate_hole();
    let a = triangulate(&p, 2.0, 1_000_000, T).unwrap();
    let b = triangulate(&p, 2.0, 1_000_000, T).unwrap();
    assert_eq!(a.tris, b.tris);
    assert_eq!(a.boundary.len(), b.boundary.len());
    assert!(a.nodes.iter().zip(&b.nodes).all(|(x, y)| x.x.to_bits() == y.x.to_bits() && x.y.to_bits() == y.y.to_bits()));
    assert_eq!(a.nodes.len(), b.nodes.len());
}

/// MEASURE condition (b): a 90 degree corner and a 61 degree corner (just above MIN_CORNER_DEG) both mesh to the
/// quality bound.
#[test]
fn ninety_and_sixty_one_degree_corners_mesh() {
    let c61 = (61.0f64).to_radians();
    // A parallelogram with corners of 61 and 119 degrees.
    let (dx, dy) = (12.0 * c61.cos(), 12.0 * c61.sin());
    let para = Profile { outer: lines(&[(0.0, 0.0), (20.0, 0.0), (20.0 + dx, dy), (dx, dy)]), holes: vec![] };
    let square = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] };
    for (name, p) in [("61 deg parallelogram", para), ("90 deg square", square)] {
        let m = triangulate(&p, 1.5, 1_000_000, T).unwrap();
        println!("{name}: {} triangles, min angle {:.3} deg", m.tris.len(), m.min_angle_deg);
        assert!(m.min_angle_deg >= volmesh_core::MIN_ANGLE_DEG);
    }
}
