//! VUGVOLGENERAL (SR1341): the bodies the general road is held to, built with brep_core at this sha (extrudes of sketch
//! profiles placed by a frame, booleans, a fillet), and the checks every general mesh passes.
#![allow(dead_code)]

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Brep, Curve, Entity};
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_4, PI, TAU};
use volmesh_core::{EntityId, Frame, GeneralMesh, Profile, Tol, Vec2, Vec3, VolMesh, t6_area};

pub const T: Tol = Tol::DEFAULT;

pub fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Profile {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let edges = (0..4)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i as u32) }
        })
        .collect();
    Profile { outer: PLoop { edges, area: (x1 - x0) * (y1 - y0) }, holes: vec![] }
}

/// A full circle profile whose seam (the arc's start) is at angle `start`.
pub fn disc(cx: f64, cy: f64, r: f64, start: f64) -> Profile {
    let arc = geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep: TAU };
    Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(0) }], area: PI * r * r }, holes: vec![] }
}

pub fn extrude(p: &Profile, z0: f64, z1: f64) -> Brep {
    brep_core::extrude(p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

pub fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Brep {
    extrude(&rect(x0, y0, x1, y1), z0, z1)
}

pub fn cyl(cx: f64, cy: f64, r: f64, z0: f64, z1: f64) -> Brep {
    extrude(&disc(cx, cy, r, 0.0), z0, z1)
}

/// (a) the cantilever bar 10 x 10 x 100.
pub fn bar() -> Brep {
    boxb(0.0, 0.0, 0.0, 10.0, 10.0, 100.0)
}
/// (b) the plate 40 x 30 x 10 minus a through hole r 5 at (20, 15): V = 12000 - 250 pi.
pub fn plate_hole() -> Brep {
    brep_core::difference(&boxb(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, -1.0, 11.0), T).unwrap()
}
/// (b) the Kirsch quarter plate (100 x 100 x `t`, a quarter hole r 10 at the origin) by booleans: the 200 x 200 x t
/// plate minus a cutter r 10 whose seam is at 45 degrees (a seam on a clip plane refuses "vertex on face" at this base),
/// intersected with [0, 150]^2 x [-1, t + 1]. V = t (10^4 - 25 pi). t = 2 is SR1336's geometry.
pub fn kirsch_quarter(t: f64) -> Brep {
    let big = boxb(-100.0, -100.0, 0.0, 100.0, 100.0, t);
    let cutter = extrude(&disc(0.0, 0.0, 10.0, FRAC_PI_4), -1.0, t + 1.0);
    let holed = brep_core::difference(&big, &cutter, T).unwrap();
    brep_core::intersection(&holed, &boxb(0.0, 0.0, -1.0, 150.0, 150.0, t + 1.0), T).unwrap()
}
/// (c) the L bracket: [0,40]x[0,10]x[0,20] joined with [-5,10]x[5,40]x[2,18]: V = 16000 + 8400 - 800 = 15600 (wait:
/// 40 x 10 x 20 = 8000, 15 x 35 x 16 = 8400, overlap 10 x 5 x 16 = 800): 15600.
pub fn bracket() -> Brep {
    brep_core::union(&boxb(0.0, 0.0, 0.0, 40.0, 10.0, 20.0), &boxb(-5.0, 5.0, 2.0, 10.0, 40.0, 18.0), T).unwrap()
}
/// (d) the plate 40 x 30 x 10 joined with a boss r 5 from z 5 to 20: V = 12000 + 250 pi.
pub fn boss() -> Brep {
    brep_core::union(&boxb(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, 5.0, 20.0), T).unwrap()
}
/// (e) the plate 40 x 30 x 10 with one vertical edge filleted r 3: V = 12000 - (9 - 9 pi / 4) 10.
pub fn filleted() -> Brep {
    let p = boxb(0.0, 0.0, 0.0, 40.0, 30.0, 10.0);
    let e = p.edges.iter().find(|e| e.name.role == brep_core::Role::Sweep).unwrap().id;
    brep_core::fillet(&p, &[e], 3.0, T).unwrap()
}
/// (f) a blind round pocket r 5, 6 deep, in the plate: V = 12000 - 150 pi.
pub fn round_pocket() -> Brep {
    brep_core::difference(&boxb(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, 4.0, 12.0), T).unwrap()
}
/// (f) a blind square pocket 20 x 10 x 5: V = 11000.
pub fn square_pocket() -> Brep {
    brep_core::difference(&boxb(0.0, 0.0, 0.0, 40.0, 30.0, 10.0), &boxb(10.0, 10.0, 5.0, 30.0, 20.0, 15.0), T).unwrap()
}
/// (g) two disjoint boxes.
pub fn disjoint() -> Brep {
    brep_core::union(&boxb(0.0, 0.0, 0.0, 10.0, 10.0, 10.0), &boxb(20.0, 0.0, 0.0, 30.0, 10.0, 10.0), T).unwrap()
}
/// (h) a thin wall 20 x 10 x 1 (thinner than the far field it is meshed at).
pub fn thin() -> Brep {
    boxb(0.0, 0.0, 0.0, 20.0, 10.0, 1.0)
}

/// One face's own area by brep_core (a copy of the body whose one shell holds that face alone: mass.rs sums faces).
pub fn face_area(b: &Brep, fi: usize) -> f64 {
    let mut c = b.clone();
    c.shells = vec![brep_core::Shell { faces: vec![fi as u32] }];
    c.solids = vec![brep_core::Solid { shells: vec![0] }];
    brep_core::area(&c).unwrap()
}

/// d N / d (x, y, z) of the T10 at volume coordinates l (tests/jacobian.rs's independent copy).
fn det_j(x: &[Vec3; 10], l: [f64; 4]) -> f64 {
    const E: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
    let dl: [[f64; 3]; 4] = [[-1.0, -1.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut g = [[0.0; 3]; 10];
    for i in 0..4 {
        for c in 0..3 {
            g[i][c] = (4.0 * l[i] - 1.0) * dl[i][c];
        }
    }
    for (k, &(i, j)) in E.iter().enumerate() {
        for c in 0..3 {
            g[4 + k][c] = 4.0 * (l[i] * dl[j][c] + l[j] * dl[i][c]);
        }
    }
    let mut col = [Vec3::ZERO; 3];
    for k in 0..10 {
        for c in 0..3 {
            col[c] += x[k] * g[k][c];
        }
    }
    col[0].dot(col[1].cross(col[2]))
}

/// The corners, fea_core's TET4 (Hammer, Marlowe & Stroud 1956) and TET11 (Keast 1986, rule 4) points.
fn jac_points() -> Vec<[f64; 4]> {
    let mut v = vec![[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let (a, b) = ((5.0 + 3.0 * 5f64.sqrt()) / 20.0, (5.0 - 5f64.sqrt()) / 20.0);
    v.extend([[a, b, b, b], [b, a, b, b], [b, b, a, b], [b, b, b, a]]);
    v.push([0.25; 4]);
    let (c, d) = (11.0 / 14.0, 1.0 / 14.0);
    v.extend([[c, d, d, d], [d, c, d, d], [d, d, c, d], [d, d, d, c]]);
    let (e, f) = ((1.0 + (5.0f64 / 14.0).sqrt()) / 4.0, (1.0 - (5.0f64 / 14.0).sqrt()) / 4.0);
    v.extend([[e, e, f, f], [e, f, e, f], [e, f, f, e], [f, e, e, f], [f, e, f, e], [f, f, e, e]]);
    v
}

/// FNV-1a 64 of every node's bits, the corner count, every tet and every boundary triangle's Debug text.
pub fn digest(m: &VolMesh) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut eat = |b: &[u8]| {
        for &x in b {
            h ^= x as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    for p in &m.nodes {
        for v in [p.x, p.y, p.z] {
            eat(&v.to_bits().to_le_bytes());
        }
    }
    eat(&m.corners.to_le_bytes());
    for t in &m.tets {
        for v in t {
            eat(&v.to_le_bytes());
        }
    }
    for b in &m.boundary {
        eat(format!("{b:?}").as_bytes());
    }
    h
}

/// What `verify` measured.
#[derive(Debug, Default, Clone)]
pub struct Report {
    pub jac_min: f64,
    pub flat_area_worst: f64,
    pub curved_area_worst: f64,
    pub volume_rel: f64,
    pub edges_checked: usize,
}

/// The checks every general mesh passes (asserting) and the figures it measures (returned): conformity, positive corner
/// tetrahedra, det J > 0 at corners + TET4 + TET11, one Name per boundary triangle resolving to its body face with all
/// six nodes on that surface, every brep vertex a mesh node (bit-equal), every brep edge covered by a chain of mesh
/// edges lying on it, per-Name areas against brep_core's.
pub fn verify(name: &str, b: &Brep, g: &GeneralMesh) -> Report {
    let m = &g.mesh;
    let (twice, once) = super::common::conformity(m).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(twice > 0 && once == m.boundary.len(), "{name}: conformity");
    assert!(super::common::all_positive(m), "{name}: a corner tetrahedron is not positive");
    let pts = jac_points();
    let mut jac_min = f64::INFINITY;
    for e in 0..m.tets.len() {
        let x = m.element(e);
        let v6 = (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0]));
        for &l in &pts {
            let d = det_j(&x, l);
            assert!(d > 0.0 && d.is_finite(), "{name}: element {e} det J {d} at {l:?}");
            jac_min = jac_min.min(d / v6);
        }
    }
    // Names: the face Id is a face of the body with that Name, all six nodes on its surface.
    let mut area: BTreeMap<u64, (f64, bool)> = BTreeMap::new();
    for bt in &m.boundary {
        let Some(Entity::Face(fi)) = b.find(bt.face) else { panic!("{name}: boundary face {:?} is not a face", bt.face) };
        let f = &b.faces[fi as usize];
        assert!(m.body.faces.iter().any(|x| x.id == bt.face && x.name == f.name), "{name}: Name (the face of the mesh's body)");
        for &n in &bt.nodes {
            let dd = f.surface.distance(m.nodes[n as usize]);
            // A mid node the road moved off its face (VOLMESH-THIN-FILLET, SR1555) is off by the move it states.
            let stated = m.moved.iter().find(|o| o.node == n).map_or(0.0, |o| o.off);
            assert!(dd <= stated + 1e-9, "{name}: node {n} {dd:e} off its face");
        }
        let x: [Vec3; 6] = std::array::from_fn(|k| m.nodes[bt.nodes[k] as usize]);
        let flat = matches!(f.surface, brep_core::Surface::Plane { .. });
        area.entry(fi as u64).or_insert((0.0, flat)).0 += t6_area(&x);
    }
    let (mut flat_worst, mut curved_worst) = (0.0f64, 0.0f64);
    for (fi, (a, flat)) in &area {
        let want = face_area(b, *fi as usize);
        let r = ((a - want) / want).abs();
        if *flat {
            flat_worst = flat_worst.max(r);
        } else {
            curved_worst = curved_worst.max(r);
        }
    }
    assert_eq!(area.len(), b.faces.len(), "{name}: every face carries triangles");
    // Sharp features: vertices are nodes; edges are chains.
    for v in &b.vertices {
        assert!(m.nodes[..m.corners as usize].iter().any(|p| p.x.to_bits() == v.p.x.to_bits() && p.y.to_bits() == v.p.y.to_bits() && p.z.to_bits() == v.p.z.to_bits()), "{name}: brep vertex {:?} is not a mesh node", v.id);
    }
    // Boundary edges with their T10 mid node (STRI65: mid 3 + k on (k, k + 1)).
    let mut medges: Vec<(u32, u32, u32)> = Vec::new();
    for bt in &m.boundary {
        for (k, (i, j)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
            let (a, c) = (bt.nodes[i], bt.nodes[j]);
            medges.push((a.min(c), a.max(c), bt.nodes[3 + k]));
        }
    }
    medges.sort();
    medges.dedup();
    for e in &b.edges {
        let on = |p: Vec3| -> Option<f64> {
            match e.curve {
                Curve::Line { o, dir } => {
                    let t = (p - o).dot(dir);
                    let d = (p - o - dir * t).mag();
                    (d <= 1e-9 && t >= e.t0 - 1e-9 && t <= e.t1 + 1e-9).then_some(t)
                }
                Curve::Circle { f, r } => {
                    let (x, y, z) = f.local(p);
                    let d = ((x * x + y * y).sqrt() - r).hypot(z);
                    let mut t = y.atan2(x);
                    while t < e.t0 - 1e-9 {
                        t += TAU;
                    }
                    while t > e.t0 + TAU - 1e-9 {
                        t -= TAU;
                    }
                    (d <= 1e-9 && t <= e.t1 + 1e-9).then_some(t)
                }
                // CROSS-MESH (SR1604), CONIC-MESH (SR1673), CONE-CYL (SR1665): a cut's curved edge, by the curve's own parameter.
                Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) => {
                    let c = brep_core::section::Section::of(&e.curve).unwrap();
                    let mut t = c.param(p);
                    while t < e.t0 - 1e-9 {
                        t += TAU;
                    }
                    while t > e.t0 + TAU - 1e-9 {
                        t -= TAU;
                    }
                    (c.point(t).dist(p) <= 1e-9 && t <= e.t1 + 1e-9).then_some(t)
                }
                _ => None,
            }
        };
        let mut cover = 0.0;
        for &(a, c, mid) in &medges {
            let (pa, pc) = (m.nodes[a as usize], m.nodes[c as usize]);
            if let (Some(ta), Some(tc), Some(_)) = (on(pa), on(pc), on(m.nodes[mid as usize])) {
                let mut dt = (tc - ta).abs();
                if !matches!(e.curve, Curve::Line { .. }) && dt > PI {
                    dt = TAU - dt;
                }
                // A mesh edge of the chain: both ends AND its mid node on the curve (a chord across a face between
                // two rim nodes has a straight mid node, off the circle, and is not counted).
                cover += dt;
            }
        }
        let want = e.t1 - e.t0;
        assert!((cover - want).abs() <= 1e-9 * want.max(1.0), "{name}: edge {:?} covered {cover} of {want}", e.id);
    }
    let st = g.stats;
    let volume_rel = ((st.volume - st.body_volume) / st.body_volume).abs();
    Report { jac_min, flat_area_worst: flat_worst, curved_area_worst: curved_worst, volume_rel, edges_checked: b.edges.len() }
}

/// VOLMESH-SHARP-KEYWAY (SR1570): a closed polygon profile, counter-clockwise.
pub fn poly(p: &[(f64, f64)]) -> Profile {
    let n = p.len();
    let edges = (0..n)
        .map(|i| PEdge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) })
        .collect();
    let area = (0..n).map(|i| 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)).sum();
    Profile { outer: PLoop { edges, area }, holes: vec![] }
}

/// VOLMESH-SHARP-KEYWAY (SR1570): a prism 20 long whose sweep edge at the origin meets at `deg` (its profile
/// (0, 0), (40, 0), (40, 20), (20 / tan deg, 20)); V = 20 x 20 (80 - 20 / tan deg) / 2.
pub fn wedge(deg: f64) -> Brep {
    let d = deg.to_radians();
    extrude(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (20.0 / d.tan(), 20.0)]), 0.0, 20.0)
}

/// VOLMESH-SHARP-KEYWAY (SR1570): a keyway flat's end wall in planes: the block 40 x 20 x 20 less, for x 20 .. 40, the
/// prism under the chord from (y 20 - b, z 20) to (y 20, z 10), b = 10 tan deg: the end wall at x 20 a right triangle
/// whose corner at the side face y 20 is `deg`; V = 16000 - 1000 tan deg.
pub fn part_flat(deg: f64) -> Brep {
    let d = deg.to_radians();
    let (a, b) = (10.0, 10.0 * d.tan());
    let (cy, cz) = (20.0 - b, 20.0);
    // The cutter's profile in (y, z), the chord extended 1 past the block both ways, closed outside it.
    let p = [(cy - d.tan(), 21.0), (cy, cz), (20.0, 20.0 - a), (21.0, 20.0 - a - 1.0 / d.tan()), (21.0, 21.0)];
    let mut q = p.to_vec();
    if poly(&q).outer.area < 0.0 {
        q.reverse();
    }
    let yz = Frame { o: Vec3::new(20.0, 0.0, 0.0), x: Vec3::Y, y: Vec3::Z, z: Vec3::X };
    let cut = brep_core::extrude(&poly(&q), &yz, Vec3::X, 21.0, T).unwrap();
    brep_core::difference(&boxb(0.0, 0.0, 0.0, 40.0, 20.0, 20.0), &cut, T).unwrap()
}

/// VOLMESH-LIP (SR1565): an enclosure's lip on a straight wall `l` long: a floor 10 x 2, a 2 mm wall to z 10, a 1 mm
/// lip 3 tall on it (y 1 .. 2); its section 20 + 16 + 3 = 39 mm2.
pub fn lip_wall(l: f64) -> Brep {
    let wall = brep_core::union(&boxb(0.0, 0.0, 0.0, l, 10.0, 2.0), &boxb(0.0, 0.0, 2.0, l, 2.0, 10.0), T).unwrap();
    brep_core::union(&wall, &boxb(0.0, 1.0, 10.0, l, 2.0, 13.0), T).unwrap()
}

/// The bar 10 x 10 x 30 minus a through hole r 2 (tests/general.rs's untangling body): V = 3000 - 120 pi.
pub fn bar_hole() -> Brep {
    brep_core::difference(&boxb(0.0, 0.0, 0.0, 10.0, 10.0, 30.0), &cyl(5.0, 5.0, 2.0, -5.0, 35.0), T).unwrap()
}

/// FORECAST-LOW-BOUND (LEDGER SR1617): `made` tetrahedra lie inside the range the forecast says, N / 2 to 2 N.
pub fn inside_the_range_said(name: &str, b: &Brep, p: &volmesh_core::MeshParams, f: &volmesh_core::SizeField, made: u32) {
    let n = volmesh_core::general_forecast(b, p, f, T).unwrap_or_else(|e| panic!("{name}: {e}")).elements;
    println!("{name}: made {made} / forecast {n} = {:.3}", made as f64 / n as f64);
    assert!((n / 2..=2 * n).contains(&(made as u64)), "{name}: {made} made, {} to {} said", n / 2, 2 * n);
}

/// The least dihedral angle (degrees) of a mesh's corner tetrahedra and its least scaled Jacobian.
pub fn least(m: &VolMesh) -> (f64, f64) {
    let mut out = (f64::INFINITY, f64::INFINITY);
    for e in 0..m.tets.len() {
        let x = m.element(e);
        out.1 = out.1.min(volmesh_core::t10_scaled_jacobian(&x));
        for (i, j, k, l) in [(0, 1, 2, 3), (1, 2, 0, 3), (0, 2, 1, 3), (0, 3, 1, 2), (1, 3, 0, 2), (2, 3, 0, 1)] {
            let a = (x[j] - x[i]).normalize().unwrap();
            let off = |q: Vec3| ((q - x[i]) - a * (q - x[i]).dot(a)).normalize().unwrap();
            out.0 = out.0.min(off(x[k]).dot(off(x[l])).clamp(-1.0, 1.0).acos().to_degrees());
        }
    }
    out
}

/// THE PROPERTY of mending (LEDGER SR1618, SR1619): the mesh with it against the mesh without it: no more elements or
/// rounds (where it saves a whole round the two meshes are of different sizes, and only the rounds are compared: SR1713), no lower least angle, no lower least scaled Jacobian, and the same mesh bit for bit when nothing was under
/// either floor. Returns (without, with).
pub fn mended(name: &str, b: &Brep, p: &volmesh_core::MeshParams, f: &volmesh_core::SizeField) -> (GeneralMesh, GeneralMesh) {
    use volmesh_core::{BAND_DIHEDRAL_DEG, GeneralOptions, MIN_SCALED_JACOBIAN, mesh_general_watched};
    let run = |mend: bool| mesh_general_watched(b, p, f, GeneralOptions { mend, ..GeneralOptions::default() }, T, &mut |_| true).unwrap_or_else(|e| panic!("{name}: {e}"));
    let (old, new) = (run(false), run(true));
    let (w, n) = (least(&old.mesh), least(&new.mesh));
    println!(
        "| {name} | {:016x} -> {:016x} | {} -> {} | {} -> {} | {:.3} -> {:.3} | {:.4} -> {:.4} | {} |",
        digest(&old.mesh), digest(&new.mesh), old.stats.elements, new.stats.elements, old.stats.rounds, new.stats.rounds, w.0, n.0, w.1, n.1, new.stats.mended
    );
    // SEAM-FLAP (SR1672): the only elements mending may add are those of the points it says it put.
    let counts = new.stats.elements as i32 <= old.stats.elements as i32 + new.stats.put_elements && new.mesh.corners <= old.mesh.corners + new.stats.put;
    assert!(new.stats.rounds < old.stats.rounds || new.stats.rounds == old.stats.rounds && counts, "{name}: the counts");
    assert!(n.0 >= w.0 - 1e-9 && n.1 >= w.1 - 1e-12, "{name}: {w:?} -> {n:?}");
    if w.0 >= BAND_DIHEDRAL_DEG && w.1 >= MIN_SCALED_JACOBIAN && old.stats.rounds == 1 {
        assert_eq!(digest(&old.mesh), digest(&new.mesh), "{name}: nothing to mend");
    }
    assert_eq!(new.mesh.folded().is_some(), n.1 < MIN_SCALED_JACOBIAN, "{name}: folded elements are said");
    (old, new)
}
