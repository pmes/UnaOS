//! Fixtures and checks shared by the volmesh_core tests: the benchmark profiles the analysis arcs will use, the
//! closed forms of the quadratic geometry, and an independent conformity check.
#![allow(dead_code)]

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use volmesh_core::{EntityId, Frame, Profile, Sweep, Tol, Tri2, Vec2, Vec3, VolMesh};

pub const T: Tol = Tol::DEFAULT;

/// A closed polygon loop through `pts` (segment i from pts[i] to pts[i + 1], sketch entity i).
pub fn lines(pts: &[(f64, f64)]) -> PLoop {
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

/// A full circle as one arc (sweep +TAU counter-clockwise, -TAU clockwise), sketch entity `src`.
pub fn circle(cx: f64, cy: f64, r: f64, sweep: f64, src: u32) -> PLoop {
    let arc = geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start: 0.0, sweep };
    PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(src) }], area: sweep.signum() * PI * r * r }
}

pub fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(f64, f64)> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// The cantilever bar's section: 10 x 10 (extruded 100 along z: L 100, b = h = 10, the plan's section 3.3 bar).
pub fn bar() -> Profile {
    Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] }
}

/// The plate with a central hole, as the plan's quarter model: 100 x 100 with a quarter hole of radius 10 centred at
/// the origin (d / W = 0.1 for the full 200 x 200 plate), extruded by the thickness 2.
pub fn quarter_plate() -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let mut edges = vec![
        PEdge::Line { from: p(10.0, 0.0), to: p(100.0, 0.0), src: EntityId(0) },
        PEdge::Line { from: p(100.0, 0.0), to: p(100.0, 100.0), src: EntityId(1) },
        PEdge::Line { from: p(100.0, 100.0), to: p(0.0, 100.0), src: EntityId(2) },
        PEdge::Line { from: p(0.0, 100.0), to: p(0.0, 10.0), src: EntityId(3) },
    ];
    let arc = geom_core::Arc2 { centre: p(0.0, 0.0), radius: 10.0, start: FRAC_PI_2, sweep: -FRAC_PI_2 };
    edges.push(PEdge::Arc { arc, src: EntityId(4) });
    Profile { outer: PLoop { edges, area: 1e4 - 25.0 * PI }, holes: vec![] }
}

/// The thick-walled cylinder's annulus: r_o 20 counter-clockwise, r_i 10 clockwise (extruded, or see `wall`).
pub fn annulus() -> Profile {
    Profile { outer: circle(0.0, 0.0, 20.0, TAU, 0), holes: vec![circle(0.0, 0.0, 10.0, -TAU, 1)] }
}

/// The thick-walled cylinder's meridian: rho in [10, 20] along x, z in [0, 20] along y (revolved about the y axis).
pub fn wall() -> Profile {
    Profile { outer: lines(&rect(10.0, 0.0, 20.0, 20.0)), holes: vec![] }
}

/// The stepped shaft's meridian: radius 10 for z in [0, 30], radius 6 for z in [30, 60]; its last side is ON the axis.
pub fn shaft() -> Profile {
    Profile { outer: lines(&[(0.0, 0.0), (10.0, 0.0), (10.0, 30.0), (6.0, 30.0), (6.0, 60.0), (0.0, 60.0)]), holes: vec![] }
}

pub fn extrude_z(p: &Profile, length: f64) -> Sweep<'_> {
    Sweep::Extrude { profile: p, frame: Frame::WORLD, dir: Vec3::Z, length }
}

pub fn revolve_y(p: &Profile, angle: f64) -> Sweep<'_> {
    Sweep::Revolve { profile: p, frame: Frame::WORLD, axis_o: Vec2::ZERO, axis_d: Vec2::Y, angle }
}

/// Circular segment minus parabolic segment of one arc piece of radius r and angle phi (> 0 to fourth order
/// r^2 phi^5 / 960): the area a quadratic edge through the piece's ends and angular midpoint leaves out.
/// Circular segment r^2 (phi - sin phi) / 2; parabolic segment (Archimedes) 2/3 chord x sagitta,
/// chord 2 r sin(phi / 2), sagitta r (1 - cos(phi / 2)).
pub fn deficit(r: f64, phi: f64) -> f64 {
    let circ = 0.5 * r * r * (phi - phi.sin());
    let parab = 2.0 / 3.0 * (2.0 * r * (phi / 2.0).sin()) * (r * (1.0 - (phi / 2.0).cos()));
    circ - parab
}

/// The arc length of the parabola through an arc piece's ends and midpoint: with a = chord / 2 and s the sagitta,
/// sqrt(a^2 + 4 s^2) + a^2 / (2 s) asinh(2 s / a) (the integral of sqrt(1 + (2 s x / a^2)^2) over [-a, a]).
pub fn parabola_length(r: f64, phi: f64) -> f64 {
    let a = r * (phi / 2.0).sin();
    let s = r * (1.0 - (phi / 2.0).cos());
    (a * a + 4.0 * s * s).sqrt() + a * a / (2.0 * s) * (2.0 * s / a).asinh()
}

/// The area of the parabolic m-gon of radius R (the cross-section a revolve of axis-parallel segments leaves):
/// m (R^2 sin(dth) / 2 + 2/3 chord sagitta), dth = 2 pi / m.
pub fn parabolic_mgon(r: f64, m: u32) -> f64 {
    let d = TAU / m as f64;
    m as f64 * (0.5 * r * r * d.sin() + 2.0 / 3.0 * (2.0 * r * (d / 2.0).sin()) * (r * (1.0 - (d / 2.0).cos())))
}

/// The area the 2D quadratic boundary encloses: the exact loop areas, each arc piece's deficit subtracted for a
/// counter-clockwise arc (material inside its circle) and added for a clockwise one (a hole's).
pub fn quadratic_area(exact: f64, plane: &Tri2, p: &Profile) -> f64 {
    let mut a = exact;
    for e in &plane.boundary {
        let l = if e.loop_ == 0 { &p.outer } else { &p.holes[e.loop_ as usize - 1] };
        if let PEdge::Arc { arc, .. } = l.edges[e.segment as usize] {
            let phi = (e.t1 - e.t0).abs();
            a -= arc.sweep.signum() * deficit(arc.radius, phi);
        }
    }
    a
}

/// The independent conformity check: every element face counted on its sorted corner triple; interior faces
/// exactly twice, and the faces used once exactly the mesh's boundary triangles (each once).
pub fn conformity(m: &VolMesh) -> Result<(usize, usize), String> {
    let mut count: BTreeMap<[u32; 3], u32> = BTreeMap::new();
    for t in &m.tets {
        for f in [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]] {
            let mut k = [t[f[0]], t[f[1]], t[f[2]]];
            k.sort();
            *count.entry(k).or_insert(0) += 1;
        }
    }
    let mut once: Vec<[u32; 3]> = Vec::new();
    let mut twice = 0;
    for (k, c) in &count {
        match c {
            1 => once.push(*k),
            2 => twice += 1,
            _ => return Err(format!("face {k:?} used {c} times")),
        }
    }
    let mut tagged: Vec<[u32; 3]> = m
        .boundary
        .iter()
        .map(|b| {
            let mut k = [b.nodes[0], b.nodes[1], b.nodes[2]];
            k.sort();
            k
        })
        .collect();
    tagged.sort();
    if tagged != once {
        return Err(format!("{} faces used once, {} boundary triangles, sets differ", once.len(), tagged.len()));
    }
    Ok((twice, once.len()))
}

/// Every corner tetrahedron's volume sign by exact orient3d (positive: orient3d negative).
pub fn all_positive(m: &VolMesh) -> bool {
    m.tets.iter().all(|t| {
        let x = |i: usize| m.nodes[t[i] as usize];
        geom_core::orient3d(x(0), x(1), x(2), x(3)) == geom_core::Predicate::Negative
    })
}

pub fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}
