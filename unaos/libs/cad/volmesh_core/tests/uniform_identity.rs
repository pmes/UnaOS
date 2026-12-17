//! VUGVOLGRADED (SR1336): the uniform mesh is unchanged, bit for bit, by the size field.
//!
//! The values below were MEASURED on the untouched source at the cut 2d2d5901b (this file alone added, src unedited;
//! the run is docs/dev/evidence/wave36-seat/vugvolgraded/identity-baseline.txt) and pinned: for every SR1329 fixture
//! and every mesh fea_core's benchmarks build (tests/bench/mod.rs `mesh`), the node, tet and boundary counts and an
//! FNV-1a 64 hash (Fowler, Noll, Vo; offset basis 0xcbf29ce484222325, prime 0x100000001b3) of every node's bits, the
//! corner count, every tet and every boundary triangle's Debug text. A size field with no source
//! (`SizeField::new()`) goes through the same road and gives the same bits.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use volmesh_core::{EntityId, MeshParams, Profile, SizeField, Sweep, Vec2, VolMesh, mesh_sweep, mesh_sweep_sized};

struct Fnv(u64);
impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf29ce484222325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= x as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
}

pub fn digest(m: &VolMesh) -> u64 {
    let mut h = Fnv::new();
    for p in &m.nodes {
        for v in [p.x, p.y, p.z] {
            h.bytes(&v.to_bits().to_le_bytes());
        }
    }
    h.bytes(&m.corners.to_le_bytes());
    for t in &m.tets {
        for v in t {
            h.bytes(&v.to_le_bytes());
        }
    }
    // VUGSTUDYNAMES (SR1364): a `BoundaryTri` no longer carries its face's generator `Name`; the Debug text the pins
    // were measured on is rebuilt with that Name read off the face of `VolMesh::body` the triangle names, so the SAME
    // bytes are hashed and an unchanged pin says the mesh, its Ids and its Names did not move.
    for b in &m.boundary {
        let name = m.body.faces.iter().find(|f| f.id == b.face).map(|f| f.name).expect("the triangle's face is a face of the mesh's body");
        h.bytes(format!("BoundaryTri {{ nodes: {:?}, element: {:?}, name: {:?}, face: {:?}, src: {:?} }}", b.nodes, b.element, name, b.face, b.src).as_bytes());
    }
    h.0
}

fn hemisphere() -> Profile {
    let pt = |x: f64, y: f64| Vec2::new(x, y);
    let arc = geom_core::Arc2 { centre: pt(0.0, 0.0), radius: 10.0, start: 0.0, sweep: FRAC_PI_2 };
    let edges = vec![
        PEdge::Line { from: pt(0.0, 0.0), to: pt(10.0, 0.0), src: EntityId(0) },
        PEdge::Arc { arc, src: EntityId(1) },
        PEdge::Line { from: pt(0.0, 10.0), to: pt(0.0, 0.0), src: EntityId(2) },
    ];
    Profile { outer: PLoop { edges, area: 25.0 * PI }, holes: vec![] }
}

/// fea_core's bench `quarter_annulus(10, 20)` (the same segments and sketch entities).
fn quarter_annulus() -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let (ri, ro) = (10.0, 20.0);
    let edges = vec![
        PEdge::Line { from: p(ri, 0.0), to: p(ro, 0.0), src: EntityId(0) },
        PEdge::Arc { arc: geom_core::Arc2 { centre: p(0.0, 0.0), radius: ro, start: 0.0, sweep: FRAC_PI_2 }, src: EntityId(1) },
        PEdge::Line { from: p(0.0, ro), to: p(0.0, ri), src: EntityId(2) },
        PEdge::Arc { arc: geom_core::Arc2 { centre: p(0.0, 0.0), radius: ri, start: FRAC_PI_2, sweep: -FRAC_PI_2 }, src: EntityId(3) },
    ];
    Profile { outer: PLoop { edges, area: PI * (ro * ro - ri * ri) / 4.0 }, holes: vec![] }
}

/// fea_core's rigid.rs chamfer body profile.
fn chamfer() -> Profile {
    Profile { outer: lines(&[(0.0, 0.0), (100.0, 0.0), (100.0, 10.0), (0.7, 10.0), (0.0, 9.3)]), holes: vec![] }
}

/// (label, profile, sweep kind: Some(length) extrude along z or None = full revolve about y, h, max_elements).
pub fn fixtures() -> Vec<(String, Profile, Option<f64>, f64, u64)> {
    let mut v = Vec::new();
    for h in [5.0, 2.5, 1.25] {
        v.push((format!("sr1329 bar h {h}"), bar(), Some(100.0), h, 5_000_000));
    }
    for h in [7.86, 3.93, 1.965] {
        v.push((format!("sr1329 quarter plate h {h}"), quarter_plate(), Some(2.0), h, 5_000_000));
        v.push((format!("sr1329 annulus h {h}"), annulus(), Some(10.0), h, 5_000_000));
        v.push((format!("sr1329 wall revolved h {h}"), wall(), None, h, 5_000_000));
        v.push((format!("sr1329 shaft revolved h {h}"), shaft(), None, h, 5_000_000));
        v.push((format!("sr1329 hemisphere h {h}"), hemisphere(), None, h, 5_000_000));
    }
    for h in [10.0, 5.0, 10.0 / 3.0] {
        v.push((format!("fea bar x100 h {h:.4}"), bar(), Some(100.0), h, 10_000_000));
    }
    v.push(("fea bar x20 h 5".into(), bar(), Some(20.0), 5.0, 10_000_000));
    for h in [7.86, 5.24, 3.93] {
        v.push((format!("fea kirsch h {h}"), quarter_plate(), Some(2.0), h, 10_000_000));
    }
    for h in [5.0, 2.5] {
        v.push((format!("fea lame h {h}"), quarter_annulus(), Some(10.0), h, 10_000_000));
    }
    v.push(("fea rigid chamfer h 1".into(), chamfer(), Some(1.0), 1.0, 10_000_000));
    v
}

pub fn sweep_of(p: &Profile, len: Option<f64>) -> Sweep<'_> {
    match len {
        Some(l) => extrude_z(p, l),
        None => revolve_y(p, TAU),
    }
}

/// (label, nodes, tets, boundary triangles, digest) measured at 2d2d5901b on the untouched source.
const PINS: [(&str, usize, usize, usize, u64); 28] = [
    ("sr1329 bar h 5", 1681, 960, 352, 0x11f966aa11148911),
    ("sr1329 bar h 2.5", 12393, 7920, 1732, 0x2f639ef02017a36f),
    ("sr1329 bar h 1.25", 92897, 63840, 7572, 0x9aa017d05a2fe619),
    ("sr1329 quarter plate h 7.86", 4122, 1959, 1440, 0x77a4a38a39e32e52),
    ("sr1329 annulus h 7.86", 735, 366, 222, 0x409b818d1fee9cf4),
    ("sr1329 wall revolved h 7.86", 1248, 672, 320, 0x9ecbf5d5bcc44c4e),
    ("sr1329 shaft revolved h 7.86", 979, 528, 240, 0x0b582e5cb87cc736),
    ("sr1329 hemisphere h 7.86", 133, 56, 48, 0x35e9e438df0d794b),
    ("sr1329 quarter plate h 3.93", 16389, 7992, 5596, 0xa9366eb55de89632),
    ("sr1329 annulus h 3.93", 3514, 2016, 772, 0xf5392c1d61cb8736),
    ("sr1329 wall revolved h 3.93", 8192, 5088, 1344, 0xaa89d01df0305192),
    ("sr1329 shaft revolved h 3.93", 6871, 4512, 800, 0xd2f02cc050846206),
    ("sr1329 hemisphere h 3.93", 1707, 1024, 320, 0x343b04a5b4827514),
    ("sr1329 quarter plate h 1.965", 108320, 64170, 22482, 0x66867d6b2c7700a0),
    ("sr1329 annulus h 1.965", 26962, 17496, 3504, 0x87c86c8c3c20ad86),
    ("sr1329 wall revolved h 1.965", 57216, 38784, 5376, 0xf29f55137e6b8854),
    ("sr1329 shaft revolved h 1.965", 61007, 43136, 3328, 0x412a5d5b0e906837),
    ("sr1329 hemisphere h 1.965", 11661, 7744, 1280, 0x704bcec8af334297),
    ("fea bar x100 h 10.0000", 273, 120, 88, 0x1ccd811dbda24b69),
    ("fea bar x100 h 5.0000", 1681, 960, 352, 0x11f966aa11148911),
    ("fea bar x100 h 3.3333", 5856, 3330, 1334, 0x25557a2b32830fbc),
    ("fea bar x20 h 5", 369, 192, 96, 0x74bd447a963ed301),
    ("fea kirsch h 7.86", 4122, 1959, 1440, 0x77a4a38a39e32e52),
    ("fea kirsch h 5.24", 9147, 4428, 3144, 0xd0a49ce77d09ed95),
    ("fea kirsch h 3.93", 16389, 7992, 5596, 0xa9366eb55de89632),
    ("fea lame h 5", 490, 234, 154, 0x1a67c0a9da6d3319),
    ("fea lame h 2.5", 3267, 1944, 628, 0x1bd3333760204496),
    ("fea rigid chamfer h 1", 25503, 12282, 8812, 0x4022b472b07ed728),
];

#[test]
fn the_uniform_meshes_are_the_measured_bits() {
    let fx = fixtures();
    assert_eq!(fx.len(), PINS.len());
    for ((label, p, len, h, max), pin) in fx.into_iter().zip(PINS) {
        assert_eq!(label, pin.0);
        let s = sweep_of(&p, len);
        let params = MeshParams { h, max_elements: max };
        let m = mesh_sweep(&s, &params, T).unwrap();
        let (n, e, b, d) = (m.mesh.nodes.len(), m.mesh.tets.len(), m.mesh.boundary.len(), digest(&m.mesh));
        println!("{label}: {n} nodes, {e} tets, {b} boundary, digest 0x{d:016x} (pinned 0x{:016x})", pin.4);
        assert_eq!((n, e, b, d), (pin.1, pin.2, pin.3, pin.4), "{label}: the uniform mesh moved");
        // The sized entry point with no source is the same road and the same bits; size_at is h everywhere.
        let z = mesh_sweep_sized(&s, &params, &SizeField::new(), T).unwrap();
        assert_eq!(digest(&z.mesh), d, "{label}: SizeField::new() differs");
        assert_eq!(z.size_at(Vec2::new(1.0, 2.0)).to_bits(), h.to_bits());
    }
}
